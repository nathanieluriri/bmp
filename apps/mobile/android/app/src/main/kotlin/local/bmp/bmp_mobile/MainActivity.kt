package local.bmp.bmp_mobile

import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjectionManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.security.SecureRandom

/// The phone's bridge to Android's audio capture.
///
/// Three channels, all narrow on purpose (spec §8.3 keeps the Flutter/Rust
/// boundary small — this one is Kotlin/Dart, and the same rule applies because
/// every sample crosses it twice):
///
///  * `bmp.local.bmp/capture` — control: consent, start, stop, and the two
///    identity strings the hub shows on its peer row.
///  * `bmp.local.bmp/audio`   — s16le PCM blocks, 48 kHz stereo.
///  * `bmp.local.bmp/net`     — the Wi-Fi multicast lock the Rust mDNS socket
///    needs before it can hear a hub's reply.
///
/// The projection itself lives in [CaptureService], not here: since Android 14,
/// `getMediaProjection` only answers when a `mediaProjection` foreground service
/// is already running, and a capture that survives the screen going off has to be
/// a service anyway.
class MainActivity : FlutterActivity() {

    companion object {
        const val SAMPLE_RATE = 48000
        const val CHANNELS = 2

        /// One packet's worth: 10 ms at 48 kHz stereo = 480 frames = 960 samples.
        const val BLOCK_SAMPLES = 960

        /// Where the pairing secret lives. Private app storage: no permission needed,
        /// and it is removed with the app, which is the right lifetime for a key.
        const val SECRET_KEY = "bmp_identity_secret"

        /// Dart reads this off the EventChannel; the service writes it.
        @Volatile
        var sink: EventChannel.EventSink? = null

        /// Everything platform-channel-related must happen on the main thread.
        val main = Handler(Looper.getMainLooper())
    }

    private var pendingGrant: MethodChannel.Result? = null
    private var multicastLock: WifiManager.MulticastLock? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)

        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CAPTURE_CHANNEL)
            .setMethodCallHandler { call, result -> onCaptureCall(call, result) }

        EventChannel(flutterEngine.dartExecutor.binaryMessenger, AUDIO_CHANNEL)
            .setStreamHandler(object : EventChannel.StreamHandler {
                override fun onListen(arguments: Any?, events: EventChannel.EventSink?) {
                    sink = events
                }

                override fun onCancel(arguments: Any?) {
                    sink = null
                }
            })

        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, NET_CHANNEL)
            .setMethodCallHandler { call, result -> onNetCall(call, result) }
    }

    private fun onCaptureCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            // AudioPlaybackCaptureConfiguration is API 29+.
            "available" -> result.success(Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q)
            "identity" -> result.success(deviceSecret())
            "name" -> result.success(Build.MODEL ?: "Android phone")
            "grant" -> requestConsent(result)
            "start" -> {
                if (CaptureService.projection == null) {
                    result.error("no_projection", "capture consent not granted", null)
                } else {
                    startCapture()
                    result.success(null)
                }
            }
            "stop" -> {
                stopCapture()
                result.success(null)
            }
            else -> result.notImplemented()
        }
    }

    private fun onNetCall(call: MethodCall, result: MethodChannel.Result) {
        if (call.method != "multicast") {
            result.notImplemented()
            return
        }
        val wifi = getSystemService(Context.WIFI_SERVICE) as? WifiManager
        if (wifi == null) {
            result.error("no_wifi", "no Wi-Fi service on this device", null)
            return
        }
        if (call.argument<Boolean>("on") == true) {
            val lock = multicastLock ?: wifi.createMulticastLock("bmp-mdns").also {
                it.setReferenceCounted(true)
                multicastLock = it
            }
            if (!lock.isHeld) {
                lock.acquire()
            }
        } else {
            multicastLock?.takeIf { it.isHeld }?.release()
        }
        result.success(null)
    }

    /** This phone's long-term pairing secret: 32 random bytes, generated on first
     *  launch and kept in the app's private preferences. The Rust side hashes it into
     *  the key pair the hub memorises, so it has to be both unguessable and durable.
     *
     *  `Settings.Secure.ANDROID_ID` was used here originally and is wrong for it: it
     *  is not secret, it is only 64 bits, it is shared with every app that bothers to
     *  read it, and it changes on a factory reset or a different signing key — which
     *  would look like an impersonating device to the hub.
     *
     *  Losing this value (clear app data, backup/restore gaps) is a designed outcome:
     *  the hub reports the phone as `key_changed` and the user approves it again. */
    private fun deviceSecret(): String {
        val prefs = getPreferences(Context.MODE_PRIVATE)
        prefs.getString(SECRET_KEY, null)?.takeIf { it.length >= 32 }?.let { return it }
        val secret = ByteArray(32).also { SecureRandom().nextBytes(it) }
            .joinToString("") { "%02x".format(it) }
        prefs.edit().putString(SECRET_KEY, secret).apply()
        return secret
    }

    private fun requestConsent(result: MethodChannel.Result) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            result.error("too_old", "Android 10 or newer is required to capture audio", null)
            return
        }
        if (CaptureService.projection != null) {
            result.success(null)
            return
        }
        if (pendingGrant != null) {
            result.error("busy", "a consent request is already open", null)
            return
        }
        pendingGrant = result
        val mgr = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        startActivityForResult(mgr.createScreenCaptureIntent(), GRANT_REQUEST)
    }

    @Deprecated("Required by the Activity result contract.")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != GRANT_REQUEST) {
            return
        }
        val reply = pendingGrant
        pendingGrant = null
        if (resultCode != RESULT_OK || data == null) {
            reply?.error("denied", "capture consent refused on the phone", null)
            return
        }
        // The service must exist before getMediaProjection on Android 14+, so the
        // token goes to it and the capture starts there.
        startCaptureService(resultCode, data)
        reply?.success(null)
    }

    private fun startCaptureService(resultCode: Int, data: Intent) {
        val intent = Intent(this, CaptureService::class.java).apply {
            action = CaptureService.ACTION_GRANT
            putExtra(CaptureService.EXTRA_RESULT_CODE, resultCode)
            putExtra(CaptureService.EXTRA_DATA, data)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(intent)
        } else {
            startService(intent)
        }
    }

    private fun startCapture() {
        val intent = Intent(this, CaptureService::class.java).apply {
            action = CaptureService.ACTION_START
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(intent)
        } else {
            startService(intent)
        }
    }

    private fun stopCapture() {
        startService(Intent(this, CaptureService::class.java).apply {
            action = CaptureService.ACTION_STOP
        })
    }

    override fun onDestroy() {
        multicastLock?.takeIf { it.isHeld }?.release()
        multicastLock = null
        stopCapture()
        super.onDestroy()
    }
}

private const val CAPTURE_CHANNEL = "bmp.local.bmp/capture"
private const val AUDIO_CHANNEL = "bmp.local.bmp/audio"
private const val NET_CHANNEL = "bmp.local.bmp/net"
private const val GRANT_REQUEST = 4711
