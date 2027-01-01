package com.annnekkk.smartdoor

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import com.annnekkk.smartdoor.data.SessionStore
import com.annnekkk.smartdoor.push.AlertSocketService
import com.annnekkk.smartdoor.ui.SmartDoorRoot
import com.annnekkk.smartdoor.ui.SmartDoorTheme

class MainActivity : ComponentActivity() {

    private val notifPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) {
            val store = SessionStore(this)
            if (store.isSignedIn && store.pushEnabled) {
                AlertSocketService.start(this)
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        requestNotificationPermissionIfNeeded()

        val store = SessionStore(this)
        if (store.isSignedIn && store.pushEnabled) {
            AlertSocketService.start(this)
        }

        setContent {
            SmartDoorTheme {
                SmartDoorRoot(
                    onRequestNotificationPermission = { requestNotificationPermissionIfNeeded() }
                )
            }
        }
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
}
