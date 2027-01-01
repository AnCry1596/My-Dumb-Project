package com.annnekkk.smartdoor.data

import android.content.Context
import com.annnekkk.smartdoor.BuildConfig
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

class SessionStore(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    private val json = Json { ignoreUnknownKeys = true }

    var serverUrl: String
        get() = prefs.getString(KEY_SERVER_URL, BuildConfig.DEFAULT_SERVER_URL)
            ?.trim()?.trimEnd('/')
            ?.ifEmpty { BuildConfig.DEFAULT_SERVER_URL }
            ?: BuildConfig.DEFAULT_SERVER_URL
        set(value) {
            prefs.edit().putString(KEY_SERVER_URL, value.trim().trimEnd('/')).apply()
        }

    var token: String?
        get() = prefs.getString(KEY_TOKEN, null)?.takeIf { it.isNotBlank() }
        set(value) {
            if (value.isNullOrBlank()) prefs.edit().remove(KEY_TOKEN).apply()
            else prefs.edit().putString(KEY_TOKEN, value).apply()
        }

    var userEmail: String?
        get() = prefs.getString(KEY_EMAIL, null)
        set(value) {
            prefs.edit().putString(KEY_EMAIL, value).apply()
        }

    var userName: String?
        get() = prefs.getString(KEY_NAME, null)
        set(value) {
            prefs.edit().putString(KEY_NAME, value).apply()
        }

    var userId: String?
        get() = prefs.getString(KEY_USER_ID, null)
        set(value) {
            prefs.edit().putString(KEY_USER_ID, value).apply()
        }

    var pushEnabled: Boolean
        get() = prefs.getBoolean(KEY_PUSH_ENABLED, true)
        set(value) {
            prefs.edit().putBoolean(KEY_PUSH_ENABLED, value).apply()
        }

    val isSignedIn: Boolean
        get() = !token.isNullOrBlank()

    fun saveSession(user: User, jwt: String) {
        prefs.edit()
            .putString(KEY_TOKEN, jwt)
            .putString(KEY_USER_ID, user.id)
            .putString(KEY_EMAIL, user.email)
            .putString(KEY_NAME, user.name)
            .apply()
    }

    fun currentUser(): User? {
        val id = userId ?: return null
        val email = userEmail ?: return null
        return User(id = id, email = email, name = userName)
    }

    fun saveCachedWifiCodes(devices: List<Device>): List<CachedWifiCode> {
        val entries = devices
            .filter { it.isOwner && it.deviceId.isNotEmpty() && !it.wifiConfigCode.isNullOrBlank() }
            .map {
                CachedWifiCode(
                    id = it.id,
                    deviceId = it.deviceId,
                    name = it.name,
                    apSsid = it.resolvedApSsid(),
                    wifiConfigCode = it.wifiConfigCode!!
                )
            }
        runCatching {
            prefs.edit().putString(KEY_CACHED_WIFI_CODES, json.encodeToString(entries)).apply()
        }
        return entries
    }

    fun loadCachedWifiCodes(): List<CachedWifiCode> {
        val raw = prefs.getString(KEY_CACHED_WIFI_CODES, null) ?: return emptyList()
        return runCatching { json.decodeFromString<List<CachedWifiCode>>(raw) }.getOrDefault(emptyList())
    }

    fun clearSession() {
        prefs.edit()
            .remove(KEY_TOKEN)
            .remove(KEY_USER_ID)
            .remove(KEY_EMAIL)
            .remove(KEY_NAME)
            .remove(KEY_CACHED_WIFI_CODES)
            .apply()
    }

    companion object {
        private const val PREFS_NAME = "smartdoor_session"
        private const val KEY_SERVER_URL = "server_url"
        private const val KEY_TOKEN = "jwt_token"
        private const val KEY_USER_ID = "user_id"
        private const val KEY_EMAIL = "user_email"
        private const val KEY_NAME = "user_name"
        private const val KEY_PUSH_ENABLED = "push_enabled"
        private const val KEY_CACHED_WIFI_CODES = "cached_wifi_codes"
    }
}
