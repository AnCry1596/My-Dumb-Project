package com.annnekkk.smartdoor.push

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.annnekkk.smartdoor.data.SessionStore
import com.annnekkk.smartdoor.data.WsIncomingMessage
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.json.Json
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.util.concurrent.TimeUnit

enum class PushConnectionState {
    STOPPED,
    CONNECTING,
    CONNECTED,
    RECONNECTING,
    UNAUTHORIZED
}

class AlertSocketService : Service() {

    private val json = Json { ignoreUnknownKeys = true }
    private val mainHandler = Handler(Looper.getMainLooper())
    private val client = OkHttpClient.Builder()
        .pingInterval(20, TimeUnit.SECONDS)
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .build()

    private var webSocket: WebSocket? = null
    private var retryDelayMs = 2_000L
    private var shouldRun = false

    private val reconnectRunnable = Runnable {
        if (shouldRun) connect()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val store = SessionStore(this)
        if (!store.isSignedIn || !store.pushEnabled) {
            stopSelf()
            return START_NOT_STICKY
        }

        shouldRun = true
        promoteToForeground("Connecting to SmartDoor alerts...")
        connect()
        return START_STICKY
    }

    private fun promoteToForeground(statusText: String) {
        val notif = NotificationHelper.buildServiceNotification(this, statusText)
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                ServiceCompat.startForeground(
                    this,
                    NotificationHelper.SERVICE_NOTIFICATION_ID,
                    notif,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING
                )
            } else {
                startForeground(NotificationHelper.SERVICE_NOTIFICATION_ID, notif)
            }
        } catch (_: SecurityException) {
            // Permission revoked — stop gracefully without crashing
            stopSelf()
        }
    }

    private fun connect() {
        mainHandler.removeCallbacks(reconnectRunnable)
        webSocket?.cancel()
        webSocket = null

        val store = SessionStore(this)
        val token = store.token
        if (token.isNullOrBlank() || !store.pushEnabled) {
            _state.value = PushConnectionState.STOPPED
            stopSelf()
            return
        }

        val wsBase = store.serverUrl
            .replaceFirst("https://", "wss://")
            .replaceFirst("http://", "ws://")
        val request = Request.Builder()
            .url("$wsBase/ws/user")
            .header("Authorization", "Bearer $token")
            .build()

        _state.value = PushConnectionState.CONNECTING
        webSocket = client.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                retryDelayMs = 2_000L
                _state.value = PushConnectionState.CONNECTED
                promoteToForeground("Connected to ${store.serverUrl}")
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                val msg = runCatching { json.decodeFromString<WsIncomingMessage>(text) }.getOrNull()
                    ?: return
                when (msg.type) {
                    "notification" -> {
                        NotificationHelper.showAlert(
                            context = this@AlertSocketService,
                            kind = msg.kind,
                            title = msg.title ?: "SmartDoor Alert",
                            body = msg.body.orEmpty()
                        )
                    }
                    "error" -> {
                        if (msg.code == "unauthorized") {
                            shouldRun = false
                            _state.value = PushConnectionState.UNAUTHORIZED
                            stopSelf()
                        }
                    }
                }
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                scheduleReconnect()
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                scheduleReconnect()
            }
        })
    }

    private fun scheduleReconnect() {
        if (!shouldRun) {
            _state.value = PushConnectionState.STOPPED
            return
        }
        _state.value = PushConnectionState.RECONNECTING
        promoteToForeground("Reconnecting in ${retryDelayMs / 1000}s...")
        mainHandler.removeCallbacks(reconnectRunnable)
        mainHandler.postDelayed(reconnectRunnable, retryDelayMs)
        retryDelayMs = (retryDelayMs * 2).coerceAtMost(30_000L)
    }

    override fun onDestroy() {
        shouldRun = false
        mainHandler.removeCallbacks(reconnectRunnable)
        webSocket?.close(1000, "Service stopped")
        webSocket = null
        if (_state.value != PushConnectionState.UNAUTHORIZED) {
            _state.value = PushConnectionState.STOPPED
        }
        super.onDestroy()
    }

    companion object {
        private val _state = MutableStateFlow(PushConnectionState.STOPPED)
        val state: StateFlow<PushConnectionState> = _state.asStateFlow()

        fun start(context: Context) {
            val intent = Intent(context.applicationContext, AlertSocketService::class.java)
            ContextCompat.startForegroundService(context.applicationContext, intent)
        }

        fun stop(context: Context) {
            val intent = Intent(context.applicationContext, AlertSocketService::class.java)
            context.applicationContext.stopService(intent)
        }
    }
}
