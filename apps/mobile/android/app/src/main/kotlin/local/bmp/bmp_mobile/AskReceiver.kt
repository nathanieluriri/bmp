package local.bmp.bmp_mobile

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/// Allow and Don't allow on the notification for a device asking to play. The
/// answer goes to the app, which owns the hub and its pairing decisions.
class AskReceiver : BroadcastReceiver() {

    companion object {
        const val ACTION_ANSWER = "local.bmp.bmp_mobile.ANSWER"
        const val EXTRA_ID = "device_id"
        const val EXTRA_ALLOW = "allow"
    }

    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ACTION_ANSWER) return
        val id = intent.getStringExtra(EXTRA_ID) ?: return
        MainActivity.answer(id, intent.getBooleanExtra(EXTRA_ALLOW, false))
    }
}
