package dev.kronis.watchprobe

import android.content.Context
import android.os.Build

data class HubConfig(
    val host: String,
    val port: Int,
    val ownerId: String,
    val deviceId: String
) {
    companion object {
        private const val PREFS_NAME = "kronis_watch_prefs"
        private const val KEY_HOST = "hub_host"
        private const val KEY_PORT = "hub_port"
        private const val KEY_OWNER = "owner_id"
        private const val KEY_DEVICE = "device_id"

        const val DEFAULT_HOST = "192.168.1.242"
        const val DEFAULT_PORT = 11210
        const val DEFAULT_OWNER = "dr42"
        const val SCHEMA_VERSION = 2

        fun defaultDeviceId(): String {
            val model = Build.MODEL?.trim()?.ifEmpty { "OPWWE234" } ?: "OPWWE234"
            return "watch-$model"
        }

        fun load(context: Context): HubConfig {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            return HubConfig(
                host = prefs.getString(KEY_HOST, DEFAULT_HOST) ?: DEFAULT_HOST,
                port = prefs.getInt(KEY_PORT, DEFAULT_PORT),
                ownerId = prefs.getString(KEY_OWNER, DEFAULT_OWNER) ?: DEFAULT_OWNER,
                deviceId = prefs.getString(KEY_DEVICE, defaultDeviceId()) ?: defaultDeviceId()
            )
        }

        fun save(context: Context, config: HubConfig) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            prefs.edit()
                .putString(KEY_HOST, config.host.trim())
                .putInt(KEY_PORT, config.port)
                .putString(KEY_OWNER, config.ownerId.trim().ifEmpty { DEFAULT_OWNER })
                .putString(KEY_DEVICE, config.deviceId.trim().ifEmpty { defaultDeviceId() })
                .apply()
        }
    }
}
