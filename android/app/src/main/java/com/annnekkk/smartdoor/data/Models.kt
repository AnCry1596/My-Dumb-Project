package com.annnekkk.smartdoor.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class User(
    val id: String,
    val email: String,
    val name: String? = null
)

@Serializable
data class AuthResponse(
    val ok: Boolean = true,
    val user: User,
    val token: String = ""
)

@Serializable
data class MeResponse(
    val user: User
)

@Serializable
data class ScheduleRule(
    val day: Int, // 0=Sun..6=Sat
    val start: String,
    val end: String
)

@Serializable
data class SharedUser(
    val userId: String,
    val email: String,
    val name: String? = null,
    val role: String, // "viewer" | "controller"
    val addedAt: String
)

@Serializable
data class Device(
    @SerialName("_id") val id: String,
    val deviceId: String = "",
    val ownerId: String = "",
    val ownerEmail: String? = null,
    val ownerName: String? = null,
    val name: String,
    val claimCode: String? = null,
    val wifiConfigCode: String? = null,
    val apSsid: String? = null,
    val createdAt: String = "",
    val alarmed: Boolean = true,
    val timezoneOffsetMinutes: Int = 0,
    val scheduleRules: List<ScheduleRule> = emptyList(),
    val tempOverrideUntil: String? = null,
    val tempOverrideAlarmed: Boolean? = null,
    val lastSeenAt: String? = null,
    val currentlyAlarmed: Boolean = true,
    val online: Boolean = false,
    val role: String = "owner", // "owner" | "controller" | "viewer"
    val sharedWith: List<SharedUser> = emptyList()
) {
    val isOwner: Boolean get() = role == "owner"
    val canControl: Boolean get() = role == "owner" || role == "controller"

    fun resolvedApSsid(): String {
        if (!apSsid.isNullOrBlank()) return apSsid
        return deriveApSsid(deviceId)
    }
}

fun deriveApSsid(deviceId: String): String {
    val raw = deviceId.trim().removePrefix("esp32-").removePrefix("ESP32-")
    val cleaned = raw.filter { it.isLetterOrDigit() && it.code < 128 }.uppercase()
    if (cleaned.isEmpty()) return "SmartDoor-0000"
    val suffix = if (cleaned.length >= 4) cleaned.takeLast(4) else cleaned
    return "SmartDoor-$suffix"
}

@Serializable
data class CachedWifiCode(
    val id: String,
    val deviceId: String,
    val name: String,
    val apSsid: String,
    val wifiConfigCode: String
)

@Serializable
data class CreateDeviceResponse(
    val claimCode: String,
    val deviceObjectId: String
)

@Serializable
data class RotateWifiCodeResponse(
    val ok: Boolean = true,
    val wifiConfigCode: String
)

@Serializable
data class DoorLog(
    @SerialName("_id") val id: String,
    val time: String,
    val event: String,
    val alarm: Boolean,
    val deviceId: String,
    val deviceName: String,
    val deviceRole: String = "owner"
)

@Serializable
data class LogsResponse(
    val logs: List<DoorLog>,
    val total: Long,
    val page: Int,
    val pageSize: Int
)

@Serializable
data class TestPushResponse(
    val ok: Boolean = true,
    val wsDelivered: Int = 0
)

@Serializable
data class ApiErrorBody(
    val error: String? = null
)

@Serializable
data class WsIncomingMessage(
    val type: String,
    val id: String? = null,
    val kind: String? = null,
    val title: String? = null,
    val body: String? = null,
    val deviceId: String? = null,
    val deviceName: String? = null,
    val time: String? = null,
    val code: String? = null,
    val error: String? = null
)
