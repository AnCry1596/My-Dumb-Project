package com.annnekkk.smartdoor.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Devices
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import com.annnekkk.smartdoor.data.ApiException
import com.annnekkk.smartdoor.data.SessionStore
import com.annnekkk.smartdoor.data.SmartDoorApi
import com.annnekkk.smartdoor.data.User
import com.annnekkk.smartdoor.push.AlertSocketService

@Composable
fun SmartDoorRoot(
    onRequestNotificationPermission: () -> Unit
) {
    val context = LocalContext.current
    val store = remember { SessionStore(context) }
    val api = remember { SmartDoorApi(store) }

    var user by remember { mutableStateOf(store.currentUser()) }
    var checkingSession by remember { mutableStateOf(store.isSignedIn) }
    var selectedTab by remember { mutableIntStateOf(0) }

    LaunchedEffect(Unit) {
        if (store.isSignedIn) {
            try {
                val me = api.me()
                user = me
                store.userId = me.id
                store.userEmail = me.email
                store.userName = me.name
                if (store.pushEnabled) {
                    AlertSocketService.start(context)
                }
            } catch (e: ApiException) {
                if (e.statusCode == 401) {
                    store.clearSession()
                    AlertSocketService.stop(context)
                    user = null
                }
            } catch (_: Exception) {
                // Keep cached user when temporarily offline
            } finally {
                checkingSession = false
            }
        }
    }

    if (checkingSession && user == null) {
        Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            CircularProgressIndicator()
        }
        return
    }

    val currentUser = user
    if (currentUser == null) {
        AuthScreen(
            store = store,
            api = api,
            onSignedIn = { loggedInUser, token ->
                store.saveSession(loggedInUser, token)
                user = loggedInUser
                if (store.pushEnabled) {
                    AlertSocketService.start(context)
                }
            }
        )
        return
    }

    Scaffold(
        bottomBar = {
            NavigationBar {
                NavigationBarItem(
                    selected = selectedTab == 0,
                    onClick = { selectedTab = 0 },
                    icon = { Icon(Icons.Default.History, contentDescription = "Logs") },
                    label = { Text("Logs") }
                )
                NavigationBarItem(
                    selected = selectedTab == 1,
                    onClick = { selectedTab = 1 },
                    icon = { Icon(Icons.Default.Devices, contentDescription = "Devices") },
                    label = { Text("Devices") }
                )
                NavigationBarItem(
                    selected = selectedTab == 2,
                    onClick = { selectedTab = 2 },
                    icon = { Icon(Icons.Default.Settings, contentDescription = "Settings") },
                    label = { Text("Settings") }
                )
            }
        }
    ) { innerPadding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
        ) {
            when (selectedTab) {
                0 -> LogsScreen(api = api)
                1 -> DevicesScreen(api = api)
                2 -> SettingsScreen(
                    user = currentUser,
                    store = store,
                    api = api,
                    onRequestNotificationPermission = onRequestNotificationPermission,
                    onSignedOut = {
                        AlertSocketService.stop(context)
                        store.clearSession()
                        user = null
                        selectedTab = 0
                    }
                )
            }
        }
    }
}
