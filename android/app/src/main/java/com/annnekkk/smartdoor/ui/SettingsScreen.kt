package com.annnekkk.smartdoor.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.annnekkk.smartdoor.data.SessionStore
import com.annnekkk.smartdoor.data.SmartDoorApi
import com.annnekkk.smartdoor.data.User
import com.annnekkk.smartdoor.push.AlertSocketService
import com.annnekkk.smartdoor.push.PushConnectionState
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    user: User,
    store: SessionStore,
    api: SmartDoorApi,
    onRequestNotificationPermission: () -> Unit,
    onSignedOut: () -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val wsState by AlertSocketService.state.collectAsState()

    var pushEnabled by remember { mutableStateOf(store.pushEnabled) }
    var serverUrl by remember { mutableStateOf(store.serverUrl) }
    var feedback by remember { mutableStateOf<String?>(null) }
    var testing by remember { mutableStateOf(false) }

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(title = { Text("Settings") })

        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            Card(modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Account", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                    user.name?.let { Text(it, style = MaterialTheme.typography.bodyMedium) }
                    Text(user.email, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }

            Card(modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Background Push Alerts", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                            Text(
                                text = "Live WebSocket monitor: ${
                                    when (wsState) {
                                        PushConnectionState.CONNECTED -> "Connected"
                                        PushConnectionState.CONNECTING -> "Connecting..."
                                        PushConnectionState.RECONNECTING -> "Reconnecting..."
                                        PushConnectionState.UNAUTHORIZED -> "Session expired — sign in again"
                                        PushConnectionState.STOPPED -> "Stopped"
                                    }
                                }",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        Switch(
                            checked = pushEnabled,
                            onCheckedChange = { enabled ->
                                pushEnabled = enabled
                                store.pushEnabled = enabled
                                if (enabled) {
                                    onRequestNotificationPermission()
                                    AlertSocketService.start(context)
                                } else {
                                    AlertSocketService.stop(context)
                                }
                            }
                        )
                    }

                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(
                            enabled = !testing,
                            onClick = {
                                scope.launch {
                                    testing = true
                                    feedback = null
                                    try {
                                        val res = api.sendTestPush()
                                        feedback = "Test sent (${res.wsDelivered} live socket${if (res.wsDelivered == 1) "" else "s"})."
                                    } catch (e: Exception) {
                                        feedback = "Test failed: ${e.message}"
                                    } finally {
                                        testing = false
                                    }
                                }
                            }
                        ) {
                            Text(if (testing) "Sending..." else "Send test notification")
                        }
                        OutlinedButton(onClick = onRequestNotificationPermission) {
                            Text("Permission")
                        }
                    }

                    feedback?.let {
                        Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }

            Card(modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text("Server", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                    OutlinedTextField(
                        value = serverUrl,
                        onValueChange = { serverUrl = it },
                        label = { Text("SmartDoor Server URL") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth()
                    )
                    OutlinedButton(onClick = {
                        store.serverUrl = serverUrl
                        if (store.pushEnabled) {
                            AlertSocketService.stop(context)
                            AlertSocketService.start(context)
                        }
                        feedback = "Server URL saved: ${store.serverUrl}"
                    }) {
                        Text("Save & reconnect")
                    }
                }
            }

            OutlinedButton(
                onClick = onSignedOut,
                modifier = Modifier.fillMaxWidth()
            ) {
                Text("Sign out", color = MaterialTheme.colorScheme.error)
            }
        }
    }
}
