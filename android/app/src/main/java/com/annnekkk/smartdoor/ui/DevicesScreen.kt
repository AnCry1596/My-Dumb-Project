package com.annnekkk.smartdoor.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.annnekkk.smartdoor.data.CachedWifiCode
import com.annnekkk.smartdoor.data.Device
import com.annnekkk.smartdoor.data.ScheduleRule
import com.annnekkk.smartdoor.data.SessionStore
import com.annnekkk.smartdoor.data.SmartDoorApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.time.Instant
import java.util.TimeZone

private val DAY_NAMES = listOf("Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat")

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DevicesScreen(api: SmartDoorApi) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val sessionStore = remember(context) { SessionStore(context) }

    var devices by remember { mutableStateOf<List<Device>?>(null) }
    var cachedWifiCodes by remember { mutableStateOf(sessionStore.loadCachedWifiCodes()) }
    var offlineQrTarget by remember { mutableStateOf<CachedWifiCode?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var showAddDialog by remember { mutableStateOf(false) }
    var pendingCode by remember { mutableStateOf<String?>(null) }
    var pendingDeviceObjId by remember { mutableStateOf<String?>(null) }

    suspend fun load() {
        try {
            val loaded = api.listDevices()
            devices = loaded
            cachedWifiCodes = sessionStore.saveCachedWifiCodes(loaded)
            error = null
        } catch (e: Exception) {
            error = e.message ?: "Failed to load devices"
        }
    }

    LaunchedEffect(Unit) {
        load()
        while (true) {
            delay(3_000)
            load()
        }
    }

    val stillPending = pendingDeviceObjId != null &&
        devices?.find { it.id == pendingDeviceObjId }?.deviceId.isNullOrEmpty()

    val ownedDevices = devices?.filter { it.isOwner }.orEmpty()
    val sharedDevices = devices?.filter { !it.isOwner }.orEmpty()

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("Devices") },
            actions = {
                IconButton(onClick = { scope.launch { load() } }) {
                    Icon(Icons.Default.Refresh, contentDescription = "Refresh")
                }
                IconButton(onClick = { showAddDialog = true }) {
                    Icon(Icons.Default.Add, contentDescription = "Add device")
                }
            }
        )

        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            if (pendingCode != null && stillPending) {
                item {
                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.secondary)
                    ) {
                        Column(modifier = Modifier.padding(14.dp)) {
                            Text(
                                text = "Pairing code: $pendingCode",
                                style = MaterialTheme.typography.titleMedium,
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.Bold
                            )
                            Text(
                                text = "Connect to the ESP32 \"SmartDoor-XXXX\" WiFi network (shown on its LCD) and enter your WiFi + this code. Once paired, the AP locks with WPA2 and its code + QR appear on the card.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                    }
                }
            }

            error?.let { err ->
                item {
                    Text(err, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
                if (cachedWifiCodes.isNotEmpty()) {
                    item {
                        Card(
                            modifier = Modifier.fillMaxWidth(),
                            border = BorderStroke(1.dp, Color(0xFFD97706))
                        ) {
                            Column(
                                modifier = Modifier.padding(14.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp)
                            ) {
                                Text(
                                    text = "Offline WiFi Recovery Codes (cached)",
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold
                                )
                                Text(
                                    text = "Server unreachable — use these cached WPA2 passwords & portal codes to change WiFi on your ESP32 APs.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                                cachedWifiCodes.forEach { entry ->
                                    var revealed by remember(entry.id) { mutableStateOf(false) }
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically
                                    ) {
                                        Column(modifier = Modifier.weight(1f)) {
                                            Text(entry.name, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                                            Text(
                                                text = "AP: ${entry.apSsid}",
                                                style = MaterialTheme.typography.labelSmall,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant
                                            )
                                            Text(
                                                text = if (revealed) entry.wifiConfigCode else "••••-••••",
                                                style = MaterialTheme.typography.bodyMedium,
                                                fontFamily = FontFamily.Monospace,
                                                fontWeight = FontWeight.Bold
                                            )
                                        }
                                        Row {
                                            TextButton(onClick = { revealed = !revealed }) {
                                                Text(if (revealed) "Hide" else "Show")
                                            }
                                            TextButton(onClick = {
                                                clipboard.setText(AnnotatedString(entry.wifiConfigCode))
                                            }) {
                                                Text("Copy")
                                            }
                                            TextButton(onClick = { offlineQrTarget = entry }) {
                                                Text("QR")
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if (devices == null && error == null) {
                item { Text("Loading...") }
            } else if (devices?.isEmpty() == true) {
                item { Text("No devices yet. Tap + to add one.") }
            }

            if (ownedDevices.isNotEmpty()) {
                item {
                    Text(
                        text = "MY DEVICES (${ownedDevices.size})",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 4.dp)
                    )
                }
                items(ownedDevices, key = { it.id }) { dev ->
                    DeviceCard(device = dev, api = api, onChanged = { scope.launch { load() } })
                }
            }

            if (sharedDevices.isNotEmpty()) {
                item {
                    Text(
                        text = "SHARED WITH ME (${sharedDevices.size})",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 8.dp)
                    )
                }
                items(sharedDevices, key = { it.id }) { dev ->
                    DeviceCard(device = dev, api = api, onChanged = { scope.launch { load() } })
                }
            }

            item { Spacer(modifier = Modifier.height(16.dp)) }
        }
    }

    if (showAddDialog) {
        var name by remember { mutableStateOf("") }
        var busy by remember { mutableStateOf(false) }
        AlertDialog(
            onDismissRequest = { showAddDialog = false },
            title = { Text("Add device") },
            text = {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("Device name (e.g. Front Door)") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
            },
            confirmButton = {
                Button(
                    enabled = !busy,
                    onClick = {
                        scope.launch {
                            busy = true
                            try {
                                val resp = api.createDevice(name.ifBlank { "New device" })
                                pendingCode = resp.claimCode
                                pendingDeviceObjId = resp.deviceObjectId
                                showAddDialog = false
                                load()
                            } catch (e: Exception) {
                                error = e.message
                            } finally {
                                busy = false
                            }
                        }
                    }
                ) {
                    Text(if (busy) "Creating..." else "Create")
                }
            },
            dismissButton = {
                TextButton(onClick = { showAddDialog = false }) { Text("Cancel") }
            }
        )
    }

    offlineQrTarget?.let { entry ->
        WifiQrDialog(
            deviceName = entry.name,
            apSsid = entry.apSsid,
            password = entry.wifiConfigCode,
            onDismiss = { offlineQrTarget = null }
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DeviceCard(
    device: Device,
    api: SmartDoorApi,
    onChanged: () -> Unit
) {
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboardManager.current
    var busy by remember { mutableStateOf(false) }
    var actionError by remember { mutableStateOf<String?>(null) }
    var showRenameDialog by remember { mutableStateOf(false) }
    var showScheduleDialog by remember { mutableStateOf(false) }
    var showShareDialog by remember { mutableStateOf(false) }
    var showConfirmDelete by remember { mutableStateOf(false) }
    var showConfirmLeave by remember { mutableStateOf(false) }
    var showConfirmRotateWifi by remember { mutableStateOf(false) }
    var showWifiQrDialog by remember { mutableStateOf(false) }
    var revealWifiCode by remember { mutableStateOf(false) }
    var copiedWifiCode by remember { mutableStateOf(false) }
    val resolvedApSsid = remember(device.apSsid, device.deviceId) { device.resolvedApSsid() }

    val hasOverride = remember(device.tempOverrideUntil) {
        val until = device.tempOverrideUntil ?: return@remember false
        runCatching { Instant.parse(until).isAfter(Instant.now()) }.getOrDefault(false)
    }

    fun run(block: suspend () -> Unit) {
        scope.launch {
            busy = true
            actionError = null
            try {
                block()
                onChanged()
            } catch (e: Exception) {
                actionError = e.message ?: "Action failed"
            } finally {
                busy = false
            }
        }
    }

    Card(
        modifier = Modifier.fillMaxWidth(),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline.copy(alpha = 0.4f))
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            // Header row
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.Top
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            text = device.name,
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold
                        )
                        RoleBadge(role = device.role)
                    }

                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        modifier = Modifier.padding(top = 2.dp)
                    ) {
                        if (device.deviceId.isNotEmpty()) {
                            Box(
                                modifier = Modifier
                                    .size(8.dp)
                                    .clip(CircleShape)
                                    .background(if (device.online) Color(0xFF22C55E) else Color(0xFF9CA3AF))
                            )
                            Text(
                                text = "${device.deviceId} · ${if (device.online) "Online (WS)" else "Offline"}",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        } else {
                            Text(
                                text = buildString {
                                    append("Waiting for pairing...")
                                    if (device.isOwner && !device.claimCode.isNullOrBlank()) {
                                        append(" Code: ${device.claimCode}")
                                    }
                                },
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                    }

                    if (!device.isOwner && (!device.ownerEmail.isNullOrBlank() || !device.ownerName.isNullOrBlank())) {
                        Text(
                            text = "Owner: ${device.ownerName ?: device.ownerEmail}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }

                if (device.isOwner) {
                    Row {
                        TextButton(onClick = { showRenameDialog = true }) { Text("Rename") }
                        TextButton(onClick = { showConfirmDelete = true }) {
                            Text("Remove", color = MaterialTheme.colorScheme.error)
                        }
                    }
                } else {
                    TextButton(onClick = { showConfirmLeave = true }) {
                        Text("Leave", color = MaterialTheme.colorScheme.error)
                    }
                }
            }

            actionError?.let {
                Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }

            if (device.deviceId.isNotEmpty()) {
                HorizontalDivider()

                // Alarm status + toggle
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.weight(1f)
                    ) {
                        Box(
                            modifier = Modifier
                                .size(10.dp)
                                .clip(CircleShape)
                                .background(if (device.currentlyAlarmed) Color(0xFFEF4444) else Color(0xFF9CA3AF))
                        )
                        Text(
                            text = buildString {
                                append(if (device.currentlyAlarmed) "Alarmed" else "Disalarmed")
                                if (hasOverride && device.tempOverrideUntil != null) {
                                    append(" until ${formatLocalTime(device.tempOverrideUntil)}")
                                }
                            },
                            style = MaterialTheme.typography.bodySmall
                        )
                    }

                    if (device.canControl) {
                        Button(
                            enabled = !busy,
                            onClick = { run { api.setAlarmed(device.id, !device.alarmed) } }
                        ) {
                            Text(if (device.alarmed) "Disalarm" else "Alarm")
                        }
                    } else {
                        Text(
                            text = "View-only",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }

                if (device.canControl) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        listOf(30 to "30m", 60 to "1h", 240 to "4h").forEach { (mins, label) ->
                            OutlinedButton(
                                enabled = !busy,
                                onClick = {
                                    val until = Instant.now().plusSeconds(mins * 60L).toString()
                                    run { api.setOverride(device.id, false, until) }
                                }
                            ) {
                                Text("Off $label")
                            }
                        }
                        if (hasOverride) {
                            TextButton(
                                enabled = !busy,
                                onClick = { run { api.clearOverride(device.id) } }
                            ) {
                                Text("Clear override")
                            }
                        }
                    }
                }
            }

            // Owner-only WiFi Verification Code & WPA2 AP QR
            if (device.isOwner && device.deviceId.isNotEmpty()) {
                Surface(
                    color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.5f),
                    shape = MaterialTheme.shapes.small,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Column(
                        modifier = Modifier.padding(10.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = "WiFi code · AP: $resolvedApSsid",
                                    style = MaterialTheme.typography.labelMedium,
                                    fontWeight = FontWeight.Medium
                                )
                                Text(
                                    text = when {
                                        device.wifiConfigCode.isNullOrBlank() -> "Pending firmware sync"
                                        revealWifiCode -> device.wifiConfigCode
                                        else -> "••••-••••"
                                    },
                                    style = MaterialTheme.typography.bodyMedium,
                                    fontFamily = FontFamily.Monospace,
                                    fontWeight = FontWeight.Bold
                                )
                            }
                        }
                        if (!device.wifiConfigCode.isNullOrBlank()) {
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                TextButton(onClick = { revealWifiCode = !revealWifiCode }) {
                                    Text(if (revealWifiCode) "Hide" else "Show")
                                }
                                TextButton(
                                    onClick = {
                                        clipboard.setText(AnnotatedString(device.wifiConfigCode))
                                        copiedWifiCode = true
                                        scope.launch {
                                            delay(2_000)
                                            copiedWifiCode = false
                                        }
                                    }
                                ) {
                                    Text(if (copiedWifiCode) "Copied" else "Copy")
                                }
                                TextButton(onClick = { showWifiQrDialog = true }) {
                                    Text("QR")
                                }
                                TextButton(
                                    enabled = device.online && !busy,
                                    onClick = { showConfirmRotateWifi = true }
                                ) {
                                    Text("Rotate")
                                }
                            }
                        }
                        Text(
                            text = "WPA2 password & portal code for \"$resolvedApSsid\" (cached offline for dead-WiFi recovery).",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }
            }

            // Footer links: Schedule + Share
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (device.deviceId.isNotEmpty() && (device.isOwner || device.scheduleRules.isNotEmpty())) {
                    TextButton(onClick = { showScheduleDialog = true }) {
                        Text(
                            if (device.isOwner) "Schedule (${device.scheduleRules.size})"
                            else "View schedule (${device.scheduleRules.size})"
                        )
                    }
                }
                if (device.isOwner) {
                    TextButton(onClick = { showShareDialog = true }) {
                        Text("Manage sharing (${device.sharedWith.size})")
                    }
                }
            }
        }
    }

    if (showRenameDialog) {
        var newName by remember { mutableStateOf(device.name) }
        AlertDialog(
            onDismissRequest = { showRenameDialog = false },
            title = { Text("Rename device") },
            text = {
                OutlinedTextField(
                    value = newName,
                    onValueChange = { newName = it },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
            },
            confirmButton = {
                Button(
                    enabled = newName.isNotBlank(),
                    onClick = {
                        showRenameDialog = false
                        run { api.renameDevice(device.id, newName) }
                    }
                ) { Text("Save") }
            },
            dismissButton = {
                TextButton(onClick = { showRenameDialog = false }) { Text("Cancel") }
            }
        )
    }

    if (showConfirmDelete) {
        AlertDialog(
            onDismissRequest = { showConfirmDelete = false },
            title = { Text("Remove ${device.name}?") },
            text = { Text("This permanently deletes the device and disconnects it.") },
            confirmButton = {
                Button(onClick = {
                    showConfirmDelete = false
                    run { api.deleteDevice(device.id) }
                }) { Text("Remove") }
            },
            dismissButton = {
                TextButton(onClick = { showConfirmDelete = false }) { Text("Cancel") }
            }
        )
    }

    if (showConfirmLeave) {
        AlertDialog(
            onDismissRequest = { showConfirmLeave = false },
            title = { Text("Leave ${device.name}?") },
            text = { Text("You will lose access to this device's status, logs, and notifications.") },
            confirmButton = {
                Button(onClick = {
                    showConfirmLeave = false
                    run { api.leaveDevice(device.id) }
                }) { Text("Leave") }
            },
            dismissButton = {
                TextButton(onClick = { showConfirmLeave = false }) { Text("Cancel") }
            }
        )
    }

    if (showWifiQrDialog && !device.wifiConfigCode.isNullOrBlank()) {
        WifiQrDialog(
            deviceName = device.name,
            apSsid = resolvedApSsid,
            password = device.wifiConfigCode,
            onDismiss = { showWifiQrDialog = false }
        )
    }

    if (showConfirmRotateWifi) {
        AlertDialog(
            onDismissRequest = { showConfirmRotateWifi = false },
            title = { Text("Rotate WiFi verification code?") },
            text = { Text("The ESP32 will update immediately and the previous code will stop working.") },
            confirmButton = {
                Button(onClick = {
                    showConfirmRotateWifi = false
                    run {
                        api.rotateWifiCode(device.id)
                        revealWifiCode = true
                    }
                }) { Text("Rotate") }
            },
            dismissButton = {
                TextButton(onClick = { showConfirmRotateWifi = false }) { Text("Cancel") }
            }
        )
    }

    if (showScheduleDialog) {
        ScheduleDialog(
            device = device,
            onDismiss = { showScheduleDialog = false },
            onSave = { rules ->
                showScheduleDialog = false
                val tzMinutes = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
                run { api.saveSchedule(device.id, rules, tzMinutes) }
            }
        )
    }

    if (showShareDialog && device.isOwner) {
        SharingDialog(
            device = device,
            api = api,
            onDismiss = { showShareDialog = false },
            onChanged = onChanged
        )
    }
}

@Composable
private fun WifiQrDialog(
    deviceName: String,
    apSsid: String,
    password: String,
    onDismiss: () -> Unit
) {
    val qrBitmap = remember(apSsid, password) {
        generateQrImageBitmap(buildWifiQrPayload(apSsid, password), sizePx = 512)
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Join $apSsid") },
        text = {
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Text(
                    text = "Scan with another device or copy the code below to join $deviceName's encrypted WPA2 AP, then open http://192.168.4.1.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
                qrBitmap?.let { bmp ->
                    Surface(color = Color.White, shape = MaterialTheme.shapes.medium) {
                        Image(
                            bitmap = bmp,
                            contentDescription = "WiFi QR code for $apSsid",
                            modifier = Modifier
                                .size(220.dp)
                                .padding(8.dp)
                        )
                    }
                }
                Text(
                    text = password,
                    style = MaterialTheme.typography.titleMedium,
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.Bold
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("Done") }
        }
    )
}

@Composable
private fun RoleBadge(role: String) {
    val (label, bg, fg) = when (role) {
        "owner" -> Triple("Owner", MaterialTheme.colorScheme.surfaceVariant, MaterialTheme.colorScheme.onSurfaceVariant)
        "controller" -> Triple("Shared · Controller", Color(0x263B82F6), Color(0xFF3B82F6))
        else -> Triple("Shared · Viewer", MaterialTheme.colorScheme.surfaceVariant, MaterialTheme.colorScheme.onSurfaceVariant)
    }
    Surface(color = bg, shape = MaterialTheme.shapes.small) {
        Text(
            text = label,
            color = fg,
            style = MaterialTheme.typography.labelSmall,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp)
        )
    }
}

@Composable
private fun ScheduleDialog(
    device: Device,
    onDismiss: () -> Unit,
    onSave: (List<ScheduleRule>) -> Unit
) {
    var rules by remember { mutableStateOf(device.scheduleRules) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (device.isOwner) "Weekly disalarm schedule" else "Weekly schedule") },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Text(
                    text = "Device disalarms automatically during these recurring weekly windows (HH:MM).",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )

                if (rules.isEmpty()) {
                    Text("No schedule rules.", style = MaterialTheme.typography.bodySmall)
                }

                rules.forEachIndexed { idx, rule ->
                    if (device.isOwner) {
                        var dayMenuOpen by remember { mutableStateOf(false) }
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp)
                        ) {
                            Box {
                                OutlinedButton(onClick = { dayMenuOpen = true }) {
                                    Text(DAY_NAMES.getOrElse(rule.day) { "Mon" })
                                }
                                DropdownMenu(expanded = dayMenuOpen, onDismissRequest = { dayMenuOpen = false }) {
                                    DAY_NAMES.forEachIndexed { dayIdx, label ->
                                        DropdownMenuItem(
                                            text = { Text(label) },
                                            onClick = {
                                                rules = rules.toMutableList().also { it[idx] = rule.copy(day = dayIdx) }
                                                dayMenuOpen = false
                                            }
                                        )
                                    }
                                }
                            }
                            OutlinedTextField(
                                value = rule.start,
                                onValueChange = { v ->
                                    rules = rules.toMutableList().also { it[idx] = rule.copy(start = v) }
                                },
                                singleLine = true,
                                modifier = Modifier.width(74.dp)
                            )
                            OutlinedTextField(
                                value = rule.end,
                                onValueChange = { v ->
                                    rules = rules.toMutableList().also { it[idx] = rule.copy(end = v) }
                                },
                                singleLine = true,
                                modifier = Modifier.width(74.dp)
                            )
                            IconButton(onClick = { rules = rules.filterIndexed { i, _ -> i != idx } }) {
                                Icon(Icons.Default.Delete, contentDescription = "Remove rule")
                            }
                        }
                    } else {
                        Text("${DAY_NAMES.getOrElse(rule.day) { "?" }}: ${rule.start} – ${rule.end}")
                    }
                }

                if (device.isOwner) {
                    TextButton(onClick = {
                        rules = rules + ScheduleRule(day = 1, start = "09:00", end = "17:00")
                    }) {
                        Text("+ Add window")
                    }
                }
            }
        },
        confirmButton = {
            if (device.isOwner) {
                Button(onClick = { onSave(rules) }) { Text("Save") }
            } else {
                TextButton(onClick = onDismiss) { Text("Close") }
            }
        },
        dismissButton = {
            if (device.isOwner) {
                TextButton(onClick = onDismiss) { Text("Cancel") }
            }
        }
    )
}

@Composable
private fun SharingDialog(
    device: Device,
    api: SmartDoorApi,
    onDismiss: () -> Unit,
    onChanged: () -> Unit
) {
    val scope = rememberCoroutineScope()
    var email by remember { mutableStateOf("") }
    var selectedRoleIndex by remember { mutableIntStateOf(0) } // 0 = viewer, 1 = controller
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    val roleValue = if (selectedRoleIndex == 0) "viewer" else "controller"

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Share ${device.name}") },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Text(
                    text = "Viewers see logs, status & alerts. Controllers can also alarm/disalarm.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )

                OutlinedTextField(
                    value = email,
                    onValueChange = { email = it },
                    label = { Text("User email") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(
                        onClick = { selectedRoleIndex = 0 },
                        border = BorderStroke(
                            if (selectedRoleIndex == 0) 2.dp else 1.dp,
                            if (selectedRoleIndex == 0) MaterialTheme.colorScheme.secondary else MaterialTheme.colorScheme.outline
                        )
                    ) { Text("Viewer") }
                    OutlinedButton(
                        onClick = { selectedRoleIndex = 1 },
                        border = BorderStroke(
                            if (selectedRoleIndex == 1) 2.dp else 1.dp,
                            if (selectedRoleIndex == 1) MaterialTheme.colorScheme.secondary else MaterialTheme.colorScheme.outline
                        )
                    ) { Text("Controller") }
                }

                Button(
                    enabled = !busy && email.isNotBlank(),
                    onClick = {
                        scope.launch {
                            busy = true
                            error = null
                            try {
                                api.addShare(device.id, email, roleValue)
                                email = ""
                                onChanged()
                            } catch (e: Exception) {
                                error = e.message ?: "Failed to share"
                            } finally {
                                busy = false
                            }
                        }
                    },
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Text(if (busy) "Sharing..." else "Share device")
                }

                error?.let {
                    Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }

                HorizontalDivider()

                if (device.sharedWith.isEmpty()) {
                    Text(
                        "Not shared with anyone yet.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                } else {
                    device.sharedWith.forEach { su ->
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(su.name ?: su.email, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                                if (!su.name.isNullOrBlank()) {
                                    Text(su.email, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                TextButton(
                                    enabled = !busy,
                                    onClick = {
                                        val nextRole = if (su.role == "viewer") "controller" else "viewer"
                                        scope.launch {
                                            busy = true
                                            error = null
                                            try {
                                                api.updateShareRole(device.id, su.userId, nextRole)
                                                onChanged()
                                            } catch (e: Exception) {
                                                error = e.message
                                            } finally {
                                                busy = false
                                            }
                                        }
                                    }
                                ) {
                                    Text(su.role.replaceFirstChar { it.uppercase() })
                                }
                                TextButton(
                                    enabled = !busy,
                                    onClick = {
                                        scope.launch {
                                            busy = true
                                            error = null
                                            try {
                                                api.removeShare(device.id, su.userId)
                                                onChanged()
                                            } catch (e: Exception) {
                                                error = e.message
                                            } finally {
                                                busy = false
                                            }
                                        }
                                    }
                                ) {
                                    Text("Revoke", color = MaterialTheme.colorScheme.error)
                                }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("Done") }
        }
    )
}
