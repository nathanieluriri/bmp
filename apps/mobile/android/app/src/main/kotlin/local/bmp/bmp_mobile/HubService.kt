package local.bmp.bmp_mobile

import android.app.Notification
import android.app.NotificationManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.IBinder
import android.os.SystemClock
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.concurrent.thread

/// Lets the phone be the hub: plays what Rust mixes, with the screen off and the
/// app swiped away, until someone presses Stop.
class HubService : Service() {

    companion object {
        const val ACTION_BEGIN = "local.bmp.bmp_mobile.HUB_BEGIN"
        const val ACTION_PAUSE = "local.bmp.bmp_mobile.HUB_PAUSE"
        const val ACTION_RESUME = "local.bmp.bmp_mobile.HUB_RESUME"
        const val ACTION_STOP = "local.bmp.bmp_mobile.HUB_STOP"
        const val EXTRA_ADDRESS = "address"
        private const val NOTIFICATION_ID = 48091
        private const val ORPHAN_BLOCKS = 300

        /// A queue lengthened by one bad moment comes back down after this long
        /// without another underrun, so the delay does not stay for the rest of the day.
        private const val CALM_MS = 20_000L

        @Volatile
        var running: HubService? = null
            private set
    }

    private lateinit var locks: Locks
    private lateinit var audio: AudioManager
    private lateinit var session: MediaSession
    private var player: Thread? = null
    private var address = ""
    private var held = false
    private var playingNames = emptyList<String>()

    /// The hold came from a phone call or similar, so it ends by itself.
    private var heldByFocus = false

    @Volatile
    private var playing = false

    private val attributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
        // Another capture on this phone must not send our output around in a loop.
        .setAllowedCapturePolicy(AudioAttributes.ALLOW_CAPTURE_BY_NONE)
        .build()

    private val focus by lazy {
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(attributes)
            .setOnAudioFocusChangeListener({ change ->
                when (change) {
                    AudioManager.AUDIOFOCUS_GAIN -> if (heldByFocus) hold(false)
                    AudioManager.AUDIOFOCUS_LOSS -> hold(true)
                    AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> if (!held) {
                        hold(true)
                        heldByFocus = true
                    }
                }
            }, main)
            .build()
    }

    /// Headphones came off: do not carry on through the speaker.
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = hold(true)
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        locks = Locks(this)
        audio = getSystemService(AudioManager::class.java)
        session = MediaSession(this, "BMP").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = hold(false)
                override fun onPause() = hold(true)
                override fun onStop() = finish()
            }, main)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_BEGIN -> begin(intent.getStringExtra(EXTRA_ADDRESS).orEmpty())
            ACTION_PAUSE -> hold(true)
            ACTION_RESUME -> hold(false)
            ACTION_STOP -> finish()
            else -> stopSelf()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        running = null
        if (playing) {
            playing = false
            player?.join(500)
            unregisterReceiver(unplugged)
            audio.abandonAudioFocusRequest(focus)
        }
        session.release()
        locks.release()
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    private fun finish() {
        Native.endHub()
        stopSelf()
    }

    private fun begin(where: String) {
        address = where
        startForeground(
            NOTIFICATION_ID,
            notification(),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK,
        )
        if (playing) {
            return
        }
        playing = true
        running = this
        locks.acquire(discoverable = true)
        registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
        audio.requestAudioFocus(focus)
        session.isActive = true
        showState()
        player = thread(name = "bmp-playout") { playLoop() }
    }

    private fun hold(on: Boolean) {
        heldByFocus = false
        if (held == on) {
            return
        }
        held = on
        if (!on) {
            audio.requestAudioFocus(focus)
        }
        Native.holdAll(on)
        refresh()
    }

    /// Who is playing here, as the app last saw it.
    fun show(names: List<String>, allHeld: Boolean) {
        if (names == playingNames && (allHeld == held || heldByFocus)) {
            return
        }
        playingNames = names
        // A pause pressed in the app reaches Rust there; this only keeps the
        // notification and the lock screen in step with it.
        if (!heldByFocus) held = allHeld
        refresh()
    }

    private fun refresh() {
        showState()
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, notification())
    }

    private val who: String
        get() = when (playingNames.size) {
            0 -> ""
            1 -> playingNames[0]
            2 -> "${playingNames[0]} and ${playingNames[1]}"
            else -> "${playingNames[0]} and ${playingNames.size - 1} more"
        }

    private val art by lazy {
        android.graphics.BitmapFactory.decodeResource(resources, R.drawable.notify_art)
    }

    private fun showState() {
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(
                    PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                        PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_STOP,
                )
                .setState(
                    if (held) PlaybackState.STATE_PAUSED else PlaybackState.STATE_PLAYING,
                    PlaybackState.PLAYBACK_POSITION_UNKNOWN,
                    1f,
                )
                .build(),
        )
        session.setMetadata(
            MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, title())
                .putString(MediaMetadata.METADATA_KEY_ARTIST, detail())
                .putBitmap(MediaMetadata.METADATA_KEY_ART, art)
                .build(),
        )
    }

    private fun title() = when {
        who.isEmpty() -> if (held) "Paused" else "Ready to listen"
        held -> "$who is paused"
        else -> who
    }

    private fun detail() = when {
        who.isNotEmpty() -> "Playing on this phone"
        address.isEmpty() -> "Other devices can send their sound here"
        else -> "Other devices can send their sound here, at $address"
    }

    private fun notification(): Notification = audioNotification(
        title(),
        detail(),
        listOf(
            if (held) {
                action(android.R.drawable.ic_media_play, "Resume", ACTION_RESUME)
            } else {
                action(android.R.drawable.ic_media_pause, "Pause", ACTION_PAUSE)
            },
            action(android.R.drawable.ic_menu_close_clear_cancel, "Stop", ACTION_STOP),
        ),
    ).setStyle(
        Notification.MediaStyle()
            .setMediaSession(session.sessionToken)
            .setShowActionsInCompactView(0, 1),
    ).setCategory(Notification.CATEGORY_TRANSPORT).build()

    private fun openTrack(): AudioTrack {
        val minimum = AudioTrack.getMinBufferSize(
            SAMPLE_RATE,
            AudioFormat.CHANNEL_OUT_STEREO,
            AudioFormat.ENCODING_PCM_FLOAT,
        )
        return AudioTrack.Builder()
            .setAudioAttributes(attributes)
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                    .setSampleRate(SAMPLE_RATE)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                    .build(),
            )
            .setBufferSizeInBytes(maxOf(minimum, BLOCK_SAMPLES * 4) * 4)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .build()
    }

    /// The blocking write is the clock. The track starts with a short queue and
    /// lengthens it only when this phone proves it needs more.
    private fun playLoop() {
        Native.raisePriority()
        val block = ByteBuffer.allocateDirect(BLOCK_SAMPLES * 4).order(ByteOrder.nativeOrder())
        val frames = BLOCK_SAMPLES / 2
        var orphaned = 0
        while (playing) {
            val track = try {
                openTrack()
            } catch (e: UnsupportedOperationException) {
                main.post { finish() }
                return
            }
            track.setBufferSizeInFrames(frames * 3)
            track.play()
            var underruns = track.underrunCount
            var calmSince = SystemClock.elapsedRealtime()
            while (playing) {
                orphaned = if (Native.render(block, BLOCK_SAMPLES)) 0 else orphaned + 1
                if (orphaned > ORPHAN_BLOCKS) {
                    main.post { stopSelf() }
                    break
                }
                block.position(0)
                // Negative when the output went away, for instance Bluetooth
                // dropping out: open a new track on whatever is there now.
                if (track.write(block, BLOCK_SAMPLES * 4, AudioTrack.WRITE_BLOCKING) < 0) {
                    break
                }
                val now = SystemClock.elapsedRealtime()
                if (track.underrunCount > underruns) {
                    underruns = track.underrunCount
                    track.setBufferSizeInFrames(track.bufferSizeInFrames + frames)
                    calmSince = now
                } else if (now - calmSince > CALM_MS && track.bufferSizeInFrames > frames * 3) {
                    track.setBufferSizeInFrames(track.bufferSizeInFrames - frames)
                    calmSince = now
                }
            }
            track.release()
            if (orphaned > ORPHAN_BLOCKS) {
                return
            }
        }
    }
}
