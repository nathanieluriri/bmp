package local.bmp.bmp_mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.IBinder
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.concurrent.thread

/// Owns the media-projection token and the capture thread.
///
/// A service rather than activity code for two reasons: since Android 14
/// `getMediaProjection` refuses to answer unless a `mediaProjection` foreground
/// service is already running, and the whole point of BMP is that audio keeps
/// flowing while the phone is locked or in your pocket.
///
/// It produces 10 ms blocks of s16le stereo at 48 kHz — exactly one BMP packet of
/// PCM — and hands each one to [MainActivity.sink]. Decoding, encoding and sending
/// are Rust's job.
class CaptureService : Service() {

    companion object {
        const val ACTION_GRANT = "local.bmp.bmp_mobile.GRANT"
        const val ACTION_START = "local.bmp.bmp_mobile.START"
        const val ACTION_STOP = "local.bmp.bmp_mobile.STOP"
        const val EXTRA_RESULT_CODE = "result_code"
        const val EXTRA_DATA = "result_data"

        /// Kept across the activity's own lifetime: the consent survives rotation,
        /// and `grant` must not ask the user twice.
        @Volatile
        var projection: MediaProjection? = null

        private const val CHANNEL_ID = "bmp-capture"
        private const val NOTIFICATION_ID = 48090
    }

    private var record: AudioRecord? = null
    private var pump: Thread? = null

    @Volatile
    private var pumping = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action ?: return START_NOT_STICKY
        when (action) {
            ACTION_GRANT -> {
                becomeForeground()
                val data = intent.getParcelableIntent(EXTRA_DATA)
                if (data == null) {
                    stopSelf()
                } else {
                    obtainProjection(intent.getIntExtra(EXTRA_RESULT_CODE, 0), data)
                }
            }
            // Dart says "send me audio". Without a token there is nothing to do.
            ACTION_START -> if (projection == null) stopSelf() else startPumping()
            ACTION_STOP -> stopPumping()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        stopPumping()
        releaseProjection()
        super.onDestroy()
    }

    /// `getParcelableExtra(String)` was deprecated in 33 in favour of the typed
    /// overload, which does not exist below it.
    @Suppress("DEPRECATION")
    private fun Intent.getParcelableIntent(key: String): Intent? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            getParcelableExtra(key, Intent::class.java)
        } else {
            getParcelableExtra(key)
        }

    private fun becomeForeground() {
        ensureChannel()
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("BMP")
            .setContentText("Pairing and audio capture for the PC hub")
            .setSmallIcon(android.R.drawable.stat_sys_headset)
            .setContentIntent(open)
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION,
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun ensureChannel() {
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL_ID) != null) {
            return
        }
        nm.createNotificationChannel(
            NotificationChannel(
                CHANNEL_ID,
                "BMP capture",
                NotificationManager.IMPORTANCE_LOW,
            ).apply { description = "Shown while phone audio is being streamed" },
        )
    }

    private fun obtainProjection(resultCode: Int, data: Intent) {
        if (projection != null) {
            return
        }
        val mgr = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        val token = try {
            mgr.getMediaProjection(resultCode, data)
        } catch (e: SecurityException) {
            // Android 14: no foreground service of the right type. Unreachable from
            // this file's own ordering, but never assume a platform's promises.
            stopSelf()
            null
        } ?: return
        token.registerCallback(object : MediaProjection.Callback() {
            override fun onStop() {
                // The user pressed "stop sharing" in the system sheet.
                MainActivity.main.post {
                    stopPumping()
                    releaseProjection()
                    stopSelf()
                }
            }
        }, MainActivity.main)
        projection = token
    }

    private fun releaseProjection() {
        val token = projection ?: return
        projection = null
        try {
            token.stop()
        } catch (e: IllegalStateException) {
            // Already stopped by the platform; nothing to undo.
        }
    }

    /// Only media and game audio: a phone call must never be captured, and the
    /// usage filter is how Android expresses that.
    private fun captureConfig(token: MediaProjection) =
        AudioPlaybackCaptureConfiguration.Builder(token)
            .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
            .addMatchingUsage(AudioAttributes.USAGE_GAME)
            .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
            .build()

    private fun startPumping() {
        val token = projection ?: return
        if (pumping) {
            return
        }
        val format = AudioFormat.Builder()
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setSampleRate(MainActivity.SAMPLE_RATE)
            .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
            .build()
        val minBuffer = AudioRecord.getMinBufferSize(
            MainActivity.SAMPLE_RATE,
            AudioFormat.CHANNEL_IN_STEREO,
            AudioFormat.ENCODING_PCM_16BIT,
        ).coerceAtLeast(MainActivity.BLOCK_SAMPLES * 2) * 4
        val rec = try {
            AudioRecord.Builder()
                .setAudioFormat(format)
                .setAudioPlaybackCaptureConfig(captureConfig(token))
                .setBufferSizeInBytes(minBuffer)
                .build()
        } catch (e: IllegalArgumentException) {
            stopSelf()
            null
        } ?: return
        if (rec.state != AudioRecord.STATE_INITIALIZED) {
            rec.release()
            stopSelf()
            return
        }
        rec.startRecording()
        record = rec
        pumping = true
        pump = thread(name = "bmp-capture", isDaemon = true) { pumpLoop(rec) }
    }

    /// Runs on its own thread: `AudioRecord.read` blocks until a full block is
    /// available, which at 48 kHz stereo is every 10 ms.
    private fun pumpLoop(rec: AudioRecord) {
        val samples = ShortArray(MainActivity.BLOCK_SAMPLES)
        while (pumping) {
            val n = rec.read(samples, 0, samples.size)
            if (n < 0) {
                pumping = false
                break
            }
            if (n == 0) {
                continue
            }
            val out = ByteBuffer.allocate(n * 2).order(ByteOrder.LITTLE_ENDIAN)
            for (i in 0 until n) {
                out.putShort(samples[i])
            }
            val payload = out.array()
            // Platform channels are main-thread only.
            MainActivity.main.post { MainActivity.sink?.success(payload) }
        }
    }

    private fun stopPumping() {
        pumping = false
        pump?.interrupt()
        pump = null
        val rec = record ?: return
        record = null
        try {
            rec.stop()
        } catch (e: IllegalStateException) {
            // Never started, or already stopped.
        }
        rec.release()
    }
}
