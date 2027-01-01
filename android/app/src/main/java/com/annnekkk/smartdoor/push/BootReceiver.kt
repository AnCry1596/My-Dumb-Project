package com.annnekkk.smartdoor.push

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.annnekkk.smartdoor.data.SessionStore

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.action ?: return
        if (action == Intent.ACTION_BOOT_COMPLETED || action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            val store = SessionStore(context)
            if (store.isSignedIn && store.pushEnabled) {
                AlertSocketService.start(context)
            }
        }
    }
}
