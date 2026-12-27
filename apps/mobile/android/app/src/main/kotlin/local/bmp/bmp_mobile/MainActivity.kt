package local.bmp.bmp_mobile

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.drawable.Icon
import android.media.projection.MediaProjectionManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.security.SecureRandom
import java.time.Duration
import java.time.Instant

/// Permissions, consent and the control channel. The audio itself lives in
/// [CaptureService] and [HubService], which outlast this activity.
class MainActivity : FlutterActivity() {

    companion object {
        private const val CHANNEL = "bmp.local.bmp/device"
        private const val SECRET_KEY = "bmp_identity_secret"
        private const val CONSENT = 4711
        private const val NOTIFICATIONS = 4712
        private const val MICROPHONE = 4713
        private const val ASK_NOTIFICATION = 48092

        private var channel: MethodChannel? = null
        private var current: MainActivity? = null

        /// Whoever asked for the capture, until it runs or has failed.
        private var consent: MethodChannel.Result? = null

        /// Tell the UI what the capture is doing, whoever changed it.
        fun captureChanged(on: Boolean, error: String?) {
            main.post {
                val waiting = consent
                consent = null
                when {
                    waiting == null ->
                        channel?.invokeMethod("capture", mapOf("on" to on, "error" to error))
                    on -> waiting.success(null)
                    else -> waiting.error("failed", error ?: "the capture was ended", null)
                }
            }
        }

        /// Allow or Don't allow, pressed on the notification. Without the app's
        /// engine there is nobody to decide, so the notification stays.
        fun answer(id: String, allow: Boolean) {
            main.post {
                val ch = channel ?: return@post
                ch.invokeMethod("answer", mapOf("id" to id, "allow" to allow))
                current?.getSystemService(NotificationManager::class.java)?.cancel(ASK_NOTIFICATION)
            }
        }

        fun askForMicrophone() {
            current?.requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), MICROPHONE)
        }
    }

    private var multicast: WifiManager.MulticastLock? = null

    private var onScreen = false

    /// A device waiting to be allowed, and its code. The app shows its own card,
    /// so the notification only appears while the app is out of sight.
    private var asking = Triple("", "", "")

    private var splashGone = false
    private var waitingForSplash: MethodChannel.Result? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // Without this the rings would be cut off half way on a fast phone.
            splashScreen.setOnExitAnimationListener { view ->
                val start = view.iconAnimationStart
                val length = view.iconAnimationDuration
                val left = if (start == null || length == null) 0
                else Duration.between(Instant.now(), start.plus(length)).toMillis()
                view.postDelayed({
                    view.remove()
                    splashEnded()
                }, left.coerceIn(0, 1000))
            }
        } else {
            splashGone = true
        }
        super.onCreate(savedInstanceState)
    }

    private fun splashEnded() {
        splashGone = true
        waitingForSplash?.success(null)
        waitingForSplash = null
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        current = this
        channel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL).also {
            it.setMethodCallHandler(::onCall)
        }
        if (CaptureService.running == null) {
            // Left over when the process was killed while the phone was silenced.
            CaptureService.quiet(this, false)
        }
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        channel?.setMethodCallHandler(null)
        channel = null
        consent = null
        super.cleanUpFlutterEngine(flutterEngine)
    }

    private fun onCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "identity" -> result.success(deviceSecret())
            "name" -> result.success(deviceName())
            // Keys must not travel to another phone inside a backup.
            "directory" -> result.success(noBackupFilesDir.absolutePath)
            "splash" -> if (splashGone) result.success(null) else waitingForSplash = result
            "capturing" -> result.success(CaptureService.running != null)
            "startCapture" -> startCapture(result)
            "stopCapture" -> {
                stopService(Intent(this, CaptureService::class.java))
                result.success(null)
            }
            "capturePaused" -> {
                CaptureService.running?.showPaused(call.arguments == true)
                result.success(null)
            }
            "quiet" -> {
                CaptureService.quiet(this, call.arguments == true)
                result.success(null)
            }
            "startHub" -> {
                askForNotifications()
                startForegroundService(
                    Intent(this, HubService::class.java)
                        .setAction(HubService.ACTION_BEGIN)
                        .putExtra(HubService.EXTRA_ADDRESS, call.arguments as? String),
                )
                result.success(null)
            }
            "stopHub" -> {
                stopService(Intent(this, HubService::class.java))
                ask("", "", "")
                result.success(null)
            }
            "hubNews" -> {
                val news = call.arguments as? Map<*, *>
                val names = (news?.get("playing") as? List<*>).orEmpty().filterIsInstance<String>()
                HubService.running?.show(names, news?.get("held") == true)
                ask(
                    news?.get("id") as? String ?: "",
                    news?.get("asking") as? String ?: "",
                    news?.get("code") as? String ?: "",
                )
                result.success(null)
            }
            "sendingTo" -> {
                CaptureService.running?.showTarget(call.arguments as? String ?: "")
                result.success(null)
            }
            "multicast" -> {
                holdMulticast(call.arguments == true)
                result.success(null)
            }
            else -> result.notImplemented()
        }
    }

    /// Android drops multicast and broadcast replies unless this is held.
    private fun holdMulticast(on: Boolean) {
        val lock = multicast ?: applicationContext.getSystemService(WifiManager::class.java)
            .createMulticastLock("bmp:scan")
            .also {
                it.setReferenceCounted(false)
                multicast = it
            }
        if (on) lock.acquire() else if (lock.isHeld) lock.release()
    }

    private fun deviceName(): String =
        Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME)
            ?.takeIf { it.isNotBlank() } ?: Build.MODEL ?: "Android phone"

    /// This phone's pairing secret: 32 random bytes made on first launch. Losing it
    /// (cleared app data) only means approving the phone once more.
    private fun deviceSecret(): String {
        val prefs = getPreferences(Context.MODE_PRIVATE)
        prefs.getString(SECRET_KEY, null)?.takeIf { it.length >= 32 }?.let { return it }
        val secret = ByteArray(32).also { SecureRandom().nextBytes(it) }
            .joinToString("") { "%02x".format(it) }
        prefs.edit().putString(SECRET_KEY, secret).commit()
        return secret
    }

    private fun missing(permission: String) =
        checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED

    private fun askForNotifications(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            !missing(Manifest.permission.POST_NOTIFICATIONS)
        ) {
            return false
        }
        requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), NOTIFICATIONS)
        return true
    }

    private fun startCapture(result: MethodChannel.Result) {
        if (CaptureService.running != null) {
            return result.success(null)
        }
        if (consent != null) {
            return result.error("busy", "the consent request is already open", null)
        }
        consent = result
        // Before Android 12 the capture needs the microphone permission, although
        // the microphone is never used.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S &&
            missing(Manifest.permission.RECORD_AUDIO)
        ) {
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), MICROPHONE)
        } else if (!askForNotifications()) {
            askForConsent()
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (consent == null) {
            return
        }
        when {
            requestCode == MICROPHONE && missing(Manifest.permission.RECORD_AUDIO) ->
                captureChanged(false, "Android needs the audio permission to capture sound")
            requestCode == MICROPHONE || requestCode == NOTIFICATIONS -> askForConsent()
        }
    }

    private fun askForConsent() {
        val projection = getSystemService(MediaProjectionManager::class.java)
        startActivityForResult(projection.createScreenCaptureIntent(), CONSENT)
    }

    @Deprecated("Required by the Activity result contract.")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != CONSENT) {
            return
        }
        if (resultCode != Activity.RESULT_OK || data == null) {
            return captureChanged(false, "capture was not allowed on this phone")
        }
        startForegroundService(
            Intent(this, CaptureService::class.java)
                .setAction(CaptureService.ACTION_BEGIN)
                .putExtra(CaptureService.EXTRA_RESULT_CODE, resultCode)
                .putExtra(CaptureService.EXTRA_DATA, data),
        )
    }

    override fun onResume() {
        super.onResume()
        onScreen = true
        showAsk()
    }

    override fun onPause() {
        onScreen = false
        showAsk()
        super.onPause()
    }

    private fun ask(id: String, name: String, code: String) {
        val now = Triple(id, name, code)
        if (asking != now) {
            asking = now
            showAsk()
        }
    }

    private fun answerIntent(id: String, allow: Boolean) = PendingIntent.getBroadcast(
        this,
        if (allow) 1 else 2,
        Intent(this, AskReceiver::class.java)
            .setAction(AskReceiver.ACTION_ANSWER)
            .putExtra(AskReceiver.EXTRA_ID, id)
            .putExtra(AskReceiver.EXTRA_ALLOW, allow),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    private fun showAsk() {
        val manager = getSystemService(NotificationManager::class.java)
        val (id, name, code) = asking
        if (onScreen || name.isEmpty()) {
            return manager.cancel(ASK_NOTIFICATION)
        }
        notificationChannels()
        val spaced = if (code.length == 6) "${code.take(3)} ${code.drop(3)}" else code
        val hidden = Notification.Builder(this, ASK_CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_bmp)
            .setContentTitle("A device wants to play here")
            .setContentText("Open BMP to answer")
            .build()
        manager.notify(
            ASK_NOTIFICATION,
            Notification.Builder(this, ASK_CHANNEL)
                .setSmallIcon(R.drawable.ic_stat_bmp)
                .setLargeIcon(Icon.createWithResource(this, R.drawable.notify_art))
                .setColor(getColor(R.color.accent))
                .setContentTitle("Let $name play here?")
                .setContentText("Allow it only if its screen shows $spaced.")
                .setStyle(Notification.BigTextStyle())
                .setContentIntent(openApp())
                .setAutoCancel(true)
                .setTimeoutAfter(120_000)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setPublicVersion(hidden)
                .apply {
                    if (id.isNotEmpty()) {
                        addAction(answerAction("Don't allow", id, false))
                        addAction(answerAction("Allow", id, true))
                    }
                }
                .build(),
        )
    }

    /// Allowing needs the phone unlocked: a locked phone must not let a stranger in.
    private fun answerAction(label: String, id: String, allow: Boolean) =
        Notification.Action.Builder(
            Icon.createWithResource(this, R.drawable.ic_stat_bmp),
            label,
            answerIntent(id, allow),
        ).apply {
            if (allow && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setAuthenticationRequired(true)
            }
        }.build()

    override fun onDestroy() {
        holdMulticast(false)
        if (current === this) current = null
        super.onDestroy()
    }
}
