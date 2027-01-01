package com.annnekkk.smartdoor.push

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.annnekkk.smartdoor.MainActivity
import com.annnekkk.smartdoor.R
import java.util.concurrent.atomic.AtomicInteger

object NotificationHelper {
    const val CHANNEL_ALARMS = "smartdoor_alarms"
    const val CHANNEL_STATUS = "smartdoor_status"
    const val CHANNEL_SERVICE = "smartdoor_service"
    const val SERVICE_NOTIFICATION_ID = 1001

    private val nextAlertId = AtomicInteger(2000)

    fun ensureChannels(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return

        val alarmChannel = NotificationChannel(
            CHANNEL_ALARMS,
            "Door Alarms",
            NotificationManager.IMPORTANCE_HIGH
        ).apply {
            description = "Immediate alerts when an alarmed door opens"
            enableVibration(true)
            vibrationPattern = longArrayOf(0, 400, 200, 400, 200, 500)
            lockscreenVisibility = Notification.VISIBILITY_PUBLIC
        }

        val statusChannel = NotificationChannel(
            CHANNEL_STATUS,
            "Device Status & Tests",
            NotificationManager.IMPORTANCE_DEFAULT
        ).apply {
            description = "Device offline/online alerts and test notifications"
        }

        val serviceChannel = NotificationChannel(
            CHANNEL_SERVICE,
            "Background Alert Monitor",
            NotificationManager.IMPORTANCE_MIN
        ).apply {
            description = "Keeps the live SmartDoor WebSocket alert connection active"
            setShowBadge(false)
        }

        manager.createNotificationChannel(alarmChannel)
        manager.createNotificationChannel(statusChannel)
        manager.createNotificationChannel(serviceChannel)
    }

    fun buildServiceNotification(context: Context, statusText: String): Notification {
        ensureChannels(context)
        val openIntent = PendingIntent.getActivity(
            context,
            0,
            Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        return NotificationCompat.Builder(context, CHANNEL_SERVICE)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("SmartDoor Alerts Active")
            .setContentText(statusText)
            .setOngoing(true)
            .setSilent(true)
            .setContentIntent(openIntent)
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .build()
    }

    fun showAlert(context: Context, kind: String?, title: String, body: String) {
        ensureChannels(context)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) return
        }

        val isAlarm = kind == "alarm" || kind == "security"
        val channel = if (isAlarm) CHANNEL_ALARMS else CHANNEL_STATUS
        val openIntent = PendingIntent.getActivity(
            context,
            nextAlertId.incrementAndGet(),
            Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val notification = NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setAutoCancel(true)
            .setContentIntent(openIntent)
            .setCategory(if (isAlarm) NotificationCompat.CATEGORY_ALARM else NotificationCompat.CATEGORY_STATUS)
            .setPriority(if (isAlarm) NotificationCompat.PRIORITY_HIGH else NotificationCompat.PRIORITY_DEFAULT)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .build()

        NotificationManagerCompat.from(context).notify(nextAlertId.incrementAndGet(), notification)
    }
}
