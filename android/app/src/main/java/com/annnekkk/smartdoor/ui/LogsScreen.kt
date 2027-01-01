package com.annnekkk.smartdoor.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.annnekkk.smartdoor.data.DoorLog
import com.annnekkk.smartdoor.data.SmartDoorApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlin.math.ceil
import kotlin.math.max

private val EVENT_LABELS = mapOf(
    "DOOR_OPEN" to "Door opened",
    "DOOR_CLOSE" to "Door closed",
    "LOCK_OPEN" to "Lock unlocked (remote)",
    "LOCK_CLOSE" to "Lock locked (remote)",
    "SYSTEM_ON" to "System alarmed",
    "SYSTEM_OFF" to "System disalarmed",
    "WIFI_CHANGED" to "WiFi network changed",
    "WIFI_AUTH_FAILED" to "Failed WiFi verification code attempts",
    "FACTORY_RESET" to "Physical factory reset (BOOT button)"
)

private const val PAGE_SIZE = 25

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LogsScreen(api: SmartDoorApi) {
    val scope = rememberCoroutineScope()
    var logs by remember { mutableStateOf<List<DoorLog>?>(null) }
    var total by remember { mutableLongStateOf(0L) }
    var page by remember { mutableIntStateOf(1) }
    var error by remember { mutableStateOf<String?>(null) }

    suspend fun load() {
        try {
            val res = api.listLogs(page = page, pageSize = PAGE_SIZE)
            logs = res.logs
            total = res.total
            error = null
        } catch (e: Exception) {
            error = e.message ?: "Failed to load logs"
        }
    }

    LaunchedEffect(page) {
        load()
        if (page == 1) {
            while (true) {
                delay(5_000)
                load()
            }
        }
    }

    val totalPages = max(1, ceil(total.toDouble() / PAGE_SIZE).toInt())

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("SmartDoor Logs") },
            actions = {
                IconButton(onClick = { scope.launch { load() } }) {
                    Icon(Icons.Default.Refresh, contentDescription = "Refresh logs")
                }
            }
        )

        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            item {
                Text(
                    text = if (page == 1) {
                        "Live events across your owned and shared devices (5s refresh)."
                    } else {
                        "Page $page of $totalPages"
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(bottom = 4.dp)
                )
            }

            error?.let { err ->
                item {
                    Text(
                        text = err,
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall
                    )
                }
            }

            val itemsList = logs
            if (itemsList == null && error == null) {
                item { Text("Loading...", style = MaterialTheme.typography.bodyMedium) }
            } else if (itemsList != null && itemsList.isEmpty()) {
                item { Text("No events logged yet.", style = MaterialTheme.typography.bodyMedium) }
            } else if (itemsList != null) {
                items(itemsList, key = { it.id }) { log ->
                    LogCard(log = log)
                }
            }

            if (total > PAGE_SIZE) {
                item {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 12.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        OutlinedButton(
                            onClick = { page = max(1, page - 1) },
                            enabled = page > 1
                        ) {
                            Text("Previous")
                        }
                        Text(
                            text = "Page $page of $totalPages",
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.padding(horizontal = 16.dp)
                        )
                        OutlinedButton(
                            onClick = { page = (page + 1).coerceAtMost(totalPages) },
                            enabled = page < totalPages,
                            colors = ButtonDefaults.outlinedButtonColors()
                        ) {
                            Text("Next")
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun LogCard(log: DoorLog) {
    val container = if (log.alarm) Color(0x26EF4444) else MaterialTheme.colorScheme.surface
    val border = if (log.alarm) Color(0xFFEF4444) else MaterialTheme.colorScheme.outline.copy(alpha = 0.4f)

    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = container),
        border = BorderStroke(1.dp, border)
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        text = EVENT_LABELS[log.event] ?: log.event,
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.Medium
                    )
                    if (log.alarm) {
                        Text(
                            text = "ALARM",
                            style = MaterialTheme.typography.labelSmall,
                            fontWeight = FontWeight.Bold,
                            color = MaterialTheme.colorScheme.error
                        )
                    }
                }
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        text = log.deviceName,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    if (log.deviceRole != "owner") {
                        Surface(
                            color = MaterialTheme.colorScheme.surfaceVariant,
                            shape = MaterialTheme.shapes.small
                        ) {
                            Text(
                                text = "Shared",
                                style = MaterialTheme.typography.labelSmall,
                                modifier = Modifier.padding(horizontal = 6.dp, vertical = 1.dp)
                            )
                        }
                    }
                }
            }
            Text(
                text = formatLocalTime(log.time),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

internal fun formatLocalTime(iso: String): String {
    return runCatching {
        val dt = Instant.parse(iso).atZone(ZoneId.systemDefault())
        DateTimeFormatter.ofLocalizedDateTime(FormatStyle.SHORT).format(dt)
    }.getOrDefault(iso)
}
