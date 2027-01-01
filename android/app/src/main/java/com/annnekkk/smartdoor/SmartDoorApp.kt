package com.annnekkk.smartdoor

import android.app.Application
import com.annnekkk.smartdoor.push.NotificationHelper

class SmartDoorApp : Application() {
    override fun onCreate() {
        super.onCreate()
        NotificationHelper.ensureChannels(this)
    }
}
