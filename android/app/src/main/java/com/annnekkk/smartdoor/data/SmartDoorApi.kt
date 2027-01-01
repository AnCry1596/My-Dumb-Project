package com.annnekkk.smartdoor.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.util.concurrent.TimeUnit

class ApiException(val statusCode: Int, message: String) : Exception(message)

class SmartDoorApi(private val store: SessionStore) {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    private val client = OkHttpClient.Builder()
        .connectTimeout(12, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .writeTimeout(15, TimeUnit.SECONDS)
        .build()

    private val jsonMedia = "application/json; charset=utf-8".toMediaType()

    private suspend fun execute(
        method: String,
        path: String,
        bodyJson: String? = null,
        includeAuth: Boolean = true
    ): String = withContext(Dispatchers.IO) {
        val url = "${store.serverUrl}$path"
        val builder = Request.Builder().url(url)
        if (includeAuth) {
            store.token?.let { builder.header("Authorization", "Bearer $it") }
        }
        val reqBody = bodyJson?.toRequestBody(jsonMedia)
        when (method) {
            "GET" -> builder.get()
            "POST" -> builder.post(reqBody ?: "{}".toRequestBody(jsonMedia))
            "PATCH" -> builder.patch(reqBody ?: "{}".toRequestBody(jsonMedia))
            "DELETE" -> if (reqBody != null) builder.delete(reqBody) else builder.delete()
            else -> error("Unsupported method $method")
        }

        client.newCall(builder.build()).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) {
                val parsed = runCatching { json.decodeFromString<ApiErrorBody>(raw) }.getOrNull()
                throw ApiException(resp.code, parsed?.error ?: "HTTP ${resp.code}")
            }
            raw
        }
    }

    suspend fun login(email: String, password: String): AuthResponse {
        val body = buildJsonObject {
            put("email", email.trim())
            put("password", password)
        }.toString()
        val raw = execute("POST", "/api/auth/login", body, includeAuth = false)
        return json.decodeFromString(raw)
    }

    suspend fun signup(email: String, password: String, name: String?): AuthResponse {
        val body = buildJsonObject {
            put("email", email.trim())
            put("password", password)
            if (!name.isNullOrBlank()) put("name", name.trim())
        }.toString()
        val raw = execute("POST", "/api/auth/signup", body, includeAuth = false)
        return json.decodeFromString(raw)
    }

    suspend fun me(): User {
        val raw = execute("GET", "/api/auth/me")
        return json.decodeFromString<MeResponse>(raw).user
    }

    suspend fun listLogs(page: Int = 1, pageSize: Int = 25): LogsResponse {
        val raw = execute("GET", "/api/logs?page=$page&pageSize=$pageSize")
        return json.decodeFromString(raw)
    }

    suspend fun listDevices(): List<Device> {
        val raw = execute("GET", "/api/devices")
        return json.decodeFromString(raw)
    }

    suspend fun createDevice(name: String): CreateDeviceResponse {
        val body = buildJsonObject { put("name", name.trim().ifEmpty { "New device" }) }.toString()
        val raw = execute("POST", "/api/devices", body)
        return json.decodeFromString(raw)
    }

    suspend fun renameDevice(id: String, name: String) {
        execute("PATCH", "/api/devices/$id", buildJsonObject { put("name", name.trim()) }.toString())
    }

    suspend fun setAlarmed(id: String, alarmed: Boolean) {
        execute("PATCH", "/api/devices/$id", buildJsonObject { put("alarmed", alarmed) }.toString())
    }

    suspend fun setOverride(id: String, alarmed: Boolean, untilIso: String) {
        val body = buildJsonObject {
            put("overrideAlarmed", alarmed)
            put("overrideUntil", untilIso)
        }.toString()
        execute("PATCH", "/api/devices/$id", body)
    }

    suspend fun clearOverride(id: String) {
        execute("PATCH", "/api/devices/$id", buildJsonObject { put("clearOverride", true) }.toString())
    }

    suspend fun saveSchedule(id: String, rules: List<ScheduleRule>, timezoneOffsetMinutes: Int) {
        val body = buildJsonObject {
            put("timezoneOffsetMinutes", timezoneOffsetMinutes)
            put("scheduleRules", buildJsonArray {
                rules.forEach { r ->
                    add(buildJsonObject {
                        put("day", r.day)
                        put("start", r.start)
                        put("end", r.end)
                    })
                }
            })
        }.toString()
        execute("PATCH", "/api/devices/$id", body)
    }

    suspend fun deleteDevice(id: String) {
        execute("DELETE", "/api/devices/$id")
    }

    suspend fun rotateWifiCode(id: String): RotateWifiCodeResponse {
        val raw = execute("POST", "/api/devices/$id/wifi-code/rotate")
        return json.decodeFromString(raw)
    }

    suspend fun addShare(deviceId: String, email: String, role: String) {
        val body = buildJsonObject {
            put("email", email.trim())
            put("role", role)
        }.toString()
        execute("POST", "/api/devices/$deviceId/shares", body)
    }

    suspend fun updateShareRole(deviceId: String, userId: String, role: String) {
        val body = buildJsonObject { put("role", role) }.toString()
        execute("PATCH", "/api/devices/$deviceId/shares/$userId", body)
    }

    suspend fun removeShare(deviceId: String, userId: String) {
        execute("DELETE", "/api/devices/$deviceId/shares/$userId")
    }

    suspend fun leaveDevice(deviceId: String) {
        execute("POST", "/api/devices/$deviceId/leave")
    }

    suspend fun sendTestPush(): TestPushResponse {
        val raw = execute("POST", "/api/push/test")
        return json.decodeFromString(raw)
    }

    suspend fun registerMobileToken(token: String) {
        val body: JsonObject = buildJsonObject {
            put("platform", "android")
            put("token", token)
        }
        execute("POST", "/api/push/mobile", json.encodeToString(body))
    }
}
