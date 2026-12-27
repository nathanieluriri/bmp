package local.bmp.bmp_mobile

import android.app.Notification
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioPlaybackConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import android.view.KeyEvent
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.concurrent.thread

/// Captures what the phone is playing and hands it to Rust.
///
/// The service lives exactly as long as the screen-capture session. Every way out
/// (the app, the notification, the system's own Stop button, swiping the app away,
/// the hub refusing) ends in [onDestroy], and that is where the MediaProjection is
/// stopped. Until it is stopped, Android keeps telling the user it is recording.
class CaptureService : Service() {

    companion object {
        const val ACTION_BEGIN = "local.bmp.bmp_mobile.BEGIN"
        const val ACTION_TOGGLE = "local.bmp.bmp_mobile.TOGGLE"
        const val ACTION_STOP = "local.bmp.bmp_mobile.STOP"
        const val EXTRA_RESULT_CODE = "result_code"
        const val EXTRA_DATA = "result_data"

        private const val NOTIFICATION_ID = 48090
        private const val KEPT_VOLUME = "kept_volume"

        /// The capture outlives the uplink by no more than this.
        private const val ORPHAN_MS = 5000L

        private val CAPTURED = listOf(
            AudioAttributes.USAGE_MEDIA,
            AudioAttributes.USAGE_GAME,
            AudioAttributes.USAGE_UNKNOWN,
        )

        @Volatile
        var running: CaptureService? = null
            private set

        /// Silence this phone's own speaker while it sends. The capture is taken
        /// before the volume is applied, so the hub still hears everything.
        fun quiet(context: Context, on: Boolean) {
            val audio = context.getSystemService(AudioManager::class.java)
            val prefs = context.getSharedPreferences("bmp", Context.MODE_PRIVATE)
            val kept = prefs.getInt(KEPT_VOLUME, -1)
            try {
                if (on && kept < 0) {
                    val now = audio.getStreamVolume(AudioManager.STREAM_MUSIC)
                    prefs.edit().putInt(KEPT_VOLUME, now).commit()
                    audio.setStreamVolume(AudioManager.STREAM_MUSIC, 0, 0)
                } else if (!on && kept >= 0) {
                    if (audio.getStreamVolume(AudioManager.STREAM_MUSIC) == 0) {
                        audio.setStreamVolume(AudioManager.STREAM_MUSIC, kept, 0)
                    }
                    prefs.edit().remove(KEPT_VOLUME).apply()
                }
            } catch (e: SecurityException) {
                // Do Not Disturb forbids volume changes.
                prefs.edit().remove(KEPT_VOLUME).apply()
            }
        }
    }

    private lateinit var locks: Locks
    private lateinit var audio: AudioManager
    private var projection: MediaProjection? = null
    private var record: AudioRecord? = null
    private var pump: Thread? = null
    private var paused = false
    private var target = ""
    private var mediaPlaying: Boolean? = null

    @Volatile
    private var pumping = false

    /// Tells the hub about a pause the moment the player stops, instead of after
    /// the silence has been recognised.
    private val playback = object : AudioManager.AudioPlaybackCallback() {
        override fun onPlaybackConfigChanged(configs: MutableList<AudioPlaybackConfiguration>) {
            val playing = configs.any { it.audioAttributes.usage in CAPTURED }
            if (playing != mediaPlaying) {
                mediaPlaying = playing
                Native.mediaPlaying(playing)
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        locks = Locks(this)
        audio = getSystemService(AudioManager::class.java)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_BEGIN -> begin(intent)
            ACTION_TOGGLE -> {
                showPaused(!paused)
                Native.pauseSource(paused)
            }
            ACTION_STOP -> finish(null)
            else -> stopSelf()
        }
        return START_NOT_STICKY
    }

    /// Swiping the app away means "stop": nobody should be recorded by an app they
    /// believe they closed.
    override fun onTaskRemoved(rootIntent: Intent?) = finish(null)

    override fun onDestroy() {
        running = null
        pumping = false
        audio.unregisterAudioPlaybackCallback(playback)
        // Stopping the recorder is what unblocks the pump thread's read.
        try {
            record?.stop()
        } catch (e: IllegalStateException) {
            // Never started.
        }
        pump?.join(500)
        record?.release()
        record = null
        projection?.let {
            projection = null
            it.stop()
        }
        quiet(this, false)
        locks.release()
        stopForeground(STOP_FOREGROUND_REMOVE)
        MainActivity.captureChanged(false, null)
        super.onDestroy()
    }

    /// End the capture and the uplink together.
    private fun finish(error: String?) {
        Native.endSource()
        if (error != null) {
            MainActivity.captureChanged(false, error)
        }
        stopSelf()
    }

    fun showPaused(on: Boolean) {
        paused = on
        refresh()
    }

    /// Where the sound goes, once the other device has said who it is.
    fun showTarget(name: String) {
        target = name
        refresh()
    }

    private fun refresh() =
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, notification())

    private fun notification(): Notification = audioNotification(
        when {
            target.isEmpty() -> if (paused) "Sending is paused" else "Sharing this phone's sound"
            paused -> "Paused for $target"
            else -> "Playing on $target"
        },
        if (paused) "Resume when you are ready. Stop also ends the screen share."
        else "Everything this phone plays goes there. Stop also ends the screen share.",
        listOf(
            if (paused) {
                action(android.R.drawable.ic_media_play, "Resume", ACTION_TOGGLE)
            } else {
                action(android.R.drawable.ic_media_pause, "Pause", ACTION_TOGGLE)
            },
            action(android.R.drawable.ic_menu_close_clear_cancel, "Stop", ACTION_STOP),
        ),
    ).setStyle(Notification.BigTextStyle())
        .liveUpdate(if (paused) "Paused" else "Sharing")
        .build()

    private fun begin(intent: Intent) {
        // Android 14 only answers getMediaProjection from a foreground service of
        // this type, so this comes first.
        startForeground(
            NOTIFICATION_ID,
            notification(),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION,
        )
        if (projection != null) {
            return
        }
        val data = intent.consent() ?: return finish("Android did not hand over the capture session")
        val token = try {
            getSystemService(MediaProjectionManager::class.java)
                .getMediaProjection(intent.getIntExtra(EXTRA_RESULT_CODE, 0), data)
        } catch (e: SecurityException) {
            null
        } ?: return finish("Android refused the capture session")
        token.registerCallback(object : MediaProjection.Callback() {
            // The user pressed Stop in the system's own sheet, or locked the phone
            // on a version that ends the session then.
            // Our own stop() also lands here, after a new session may have begun.
            override fun onStop() {
                if (projection === token) finish(null)
            }
        }, main)
        projection = token

        val rec = open(token)
        if (rec == null) {
            if (hasMicPermission()) {
                return finish("Android would not start the audio capture")
            }
            // Reported first, or the answer would be taken for the consent flow's.
            finish("Android wants the audio permission first, allow it and start again")
            main.post { MainActivity.askForMicrophone() }
            return
        }
        record = rec
        locks.acquire(discoverable = false)
        pumping = true
        running = this
        audio.registerAudioPlaybackCallback(playback, main)
        pump = thread(name = "bmp-capture") { pumpLoop(rec) }
        MainActivity.captureChanged(true, null)
    }

    @Suppress("DEPRECATION")
    private fun Intent.consent(): Intent? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            getParcelableExtra(EXTRA_DATA, Intent::class.java)
        } else {
            getParcelableExtra(EXTRA_DATA)
        }

    private fun hasMicPermission() =
        checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED

    /// Media and game audio only: a phone call must never be captured.
    @android.annotation.SuppressLint("MissingPermission")
    private fun open(token: MediaProjection): AudioRecord? {
        val config = AudioPlaybackCaptureConfiguration.Builder(token)
        CAPTURED.forEach { config.addMatchingUsage(it) }
        val minimum = AudioRecord.getMinBufferSize(
            SAMPLE_RATE,
            AudioFormat.CHANNEL_IN_STEREO,
            AudioFormat.ENCODING_PCM_16BIT,
        )
        return try {
            AudioRecord.Builder()
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setSampleRate(SAMPLE_RATE)
                        .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
                        .build(),
                )
                .setAudioPlaybackCaptureConfig(config.build())
                .setBufferSizeInBytes(maxOf(minimum, BLOCK_SAMPLES * 2) * 4)
                .build()
                .also { it.startRecording() }
                .takeIf { it.recordingState == AudioRecord.RECORDSTATE_RECORDING }
        } catch (e: RuntimeException) {
            // Refusals arrive as SecurityException, UnsupportedOperationException or
            // IllegalStateException depending on the Android version.
            null
        }
    }

    private fun pumpLoop(rec: AudioRecord) {
        Native.raisePriority()
        val block = ByteBuffer.allocateDirect(BLOCK_SAMPLES * 2).order(ByteOrder.nativeOrder())
        var orphaned = 0L
        while (pumping) {
            val bytes = rec.read(block, BLOCK_SAMPLES * 2)
            if (!pumping || bytes == 0) {
                continue
            }
            if (bytes < 0) {
                main.post { finish("Android ended the audio capture") }
                return
            }
            val command = Native.push(block, bytes / 2)
            if (command >= 0) {
                orphaned = 0
                pressMediaKey(command)
                continue
            }
            val now = SystemClock.elapsedRealtime()
            if (orphaned == 0L) {
                orphaned = now
            } else if (now - orphaned > ORPHAN_MS) {
                main.post { finish(null) }
                return
            }
        }
    }

    private fun pressMediaKey(command: Int) {
        val code = when (command) {
            1 -> KeyEvent.KEYCODE_MEDIA_PAUSE
            2 -> KeyEvent.KEYCODE_MEDIA_PLAY
            3 -> KeyEvent.KEYCODE_MEDIA_NEXT
            4 -> KeyEvent.KEYCODE_MEDIA_PREVIOUS
            else -> return
        }
        audio.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, code))
        audio.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_UP, code))
    }
}
