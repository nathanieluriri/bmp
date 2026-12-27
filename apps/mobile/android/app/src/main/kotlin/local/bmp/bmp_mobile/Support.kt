package local.bmp.bmp_mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager

const val SAMPLE_RATE = 48000

/// One packet's worth: 10 ms of stereo.
const val BLOCK_SAMPLES = 960

val main = Handler(Looper.getMainLooper())

/// Everything that has to be held for audio to keep flowing with the screen off.
/// Wi-Fi power saving alone delivers packets in bursts 100 ms apart.
class Locks(context: Context) {
    private val wifi = context.applicationContext.getSystemService(WifiManager::class.java)
    private val cpu = context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "bmp:audio")

    @Suppress("DEPRECATION")
    private val radio = wifi.createWifiLock(
        // Low latency only counts while the app is on screen, so older versions
        // get the mode that also works in a pocket. Android 14 merged the two.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            WifiManager.WIFI_MODE_FULL_LOW_LATENCY
        } else {
            WifiManager.WIFI_MODE_FULL_HIGH_PERF
        },
        "bmp:audio",
    )
    private val multicast = wifi.createMulticastLock("bmp:hub")

    fun acquire(discoverable: Boolean) {
        if (!cpu.isHeld) cpu.acquire()
        if (!radio.isHeld) radio.acquire()
        if (discoverable && !multicast.isHeld) multicast.acquire()
    }

    fun release() {
        if (cpu.isHeld) cpu.release()
        if (radio.isHeld) radio.release()
        if (multicast.isHeld) multicast.release()
    }
}

const val AUDIO_CHANNEL = "bmp-audio"
const val ASK_CHANNEL = "bmp-ask"

fun Context.notificationChannels() {
    getSystemService(NotificationManager::class.java).createNotificationChannels(
        listOf(
            NotificationChannel(AUDIO_CHANNEL, "Playing and sending", NotificationManager.IMPORTANCE_LOW)
                .apply { description = "Shown while BMP is sending or receiving audio" },
            NotificationChannel(ASK_CHANNEL, "Devices asking to play", NotificationManager.IMPORTANCE_HIGH)
                .apply { description = "A device wants to play here and is waiting for your answer" },
        ),
    )
}

fun Context.openApp(): PendingIntent = PendingIntent.getActivity(
    this,
    0,
    Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
)

/// The ongoing notification both services show. Tapping it opens the app.
fun Service.audioNotification(
    title: String,
    text: String,
    actions: List<Notification.Action>,
): Notification.Builder {
    notificationChannels()
    return Notification.Builder(this, AUDIO_CHANNEL)
        .setContentTitle(title)
        .setContentText(text)
        .setSmallIcon(R.drawable.ic_stat_bmp)
        .setLargeIcon(Icon.createWithResource(this, R.drawable.notify_art))
        .setColor(getColor(R.color.accent))
        .setContentIntent(openApp())
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setShowWhen(false)
        .setActions(*actions.toTypedArray())
        .apply {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
            }
        }
}

/// Android 16 can lift an ongoing notification into a chip in the status bar, its
/// Live Update. Older versions show the plain notification. The calls go by name
/// because they are newer than the SDK this compiles against may be.
fun Notification.Builder.liveUpdate(chip: String): Notification.Builder {
    addExtras(Bundle().apply { putBoolean("android.requestPromotedOngoing", true) })
    if (Build.VERSION.SDK_INT >= 36) {
        call("setRequestPromotedOngoing", Boolean::class.javaPrimitiveType!!, true)
        call("setShortCriticalText", String::class.java, chip)
    }
    return this
}

private fun Notification.Builder.call(name: String, type: Class<*>, value: Any) {
    try {
        Notification.Builder::class.java.getMethod(name, type).invoke(this, value)
    } catch (e: ReflectiveOperationException) {
        // This version does not have it, and the extra above still asks.
    }
}

fun Service.action(icon: Int, label: String, action: String): Notification.Action {
    val intent = PendingIntent.getService(
        this,
        0,
        Intent(this, javaClass).setAction(action),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
    return Notification.Action.Builder(Icon.createWithResource(this, icon), label, intent).build()
}
