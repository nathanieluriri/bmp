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

/// The ongoing notification both services show. Tapping it opens the app.
fun Service.audioNotification(
    title: String,
    text: String,
    actions: List<Notification.Action>,
): Notification.Builder {
    val manager = getSystemService(NotificationManager::class.java)
    manager.createNotificationChannel(
        NotificationChannel("bmp-audio", "Playing and sending", NotificationManager.IMPORTANCE_LOW)
            .apply { description = "Shown while BMP is sending or receiving audio" },
    )
    val open = PendingIntent.getActivity(
        this,
        0,
        Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
    return Notification.Builder(this, "bmp-audio")
        .setContentTitle(title)
        .setContentText(text)
        .setSmallIcon(android.R.drawable.stat_sys_headset)
        .setContentIntent(open)
        .setOngoing(true)
        .setShowWhen(false)
        .setActions(*actions.toTypedArray())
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
