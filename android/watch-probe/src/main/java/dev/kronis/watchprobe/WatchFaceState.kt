package dev.kronis.watchprobe

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.BatteryManager
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceUpdateRequester
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors

data class WatchArcSpan(
    val startFrac: Float,
    val endFrac: Float,
    val colorHex: String,
    val isActive: Boolean,
    val isPast: Boolean = false
)

data class WatchFaceSnapshot(
    val activeTitle: String,
    val activeColorHex: String,
    val activeStartMs: Long,
    val dailySteps: Long,
    val dailyKcal: Double,
    val hrBpm: Double,
    val batteryPct: Int,
    val gpsMode: String,
    val staticZone: String,
    val pendingAlertTitle: String,
    val syncOk: Boolean,
    val sunriseFrac: Float,
    val sunsetFrac: Float,
    val arcSpans: List<WatchArcSpan>,
    val updatedAtMs: Long,
    val themeId: String = "void",
    val activeIcon: String = "tag-outline",
    val activeIconPath: String = ""
)

object WatchFaceState {
    private const val PREFS = "kronis_watchface_state"
    private const val KEY_JSON = "snapshot_json"
    const val ACTION_WATCHFACE_UPDATE = "dev.kronis.watchprobe.WATCHFACE_UPDATE"

    private val syncExecutor = Executors.newSingleThreadExecutor()
    @Volatile
    private var lastHubPullAttemptMs: Long = 0L
    @Volatile
    private var lastComplicationPushMs: Long = 0L
    @Volatile
    private var lastPushedStateKey: String = ""

    fun load(context: Context): WatchFaceSnapshot {
        val raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_JSON, null)
        if (raw.isNullOrEmpty()) {
            return WatchFaceSnapshot(
                activeTitle = "Kronis Ready",
                activeColorHex = "#6C63FF",
                activeStartMs = 0L,
                dailySteps = 0L,
                dailyKcal = 0.0,
                hrBpm = 0.0,
                batteryPct = readDeviceBattery(context),
                gpsMode = "idle",
                staticZone = "",
                pendingAlertTitle = "",
                syncOk = false,
                sunriseFrac = 6.25f / 24f,
                sunsetFrac = 17.75f / 24f,
                arcSpans = emptyList(),
                updatedAtMs = 0L,
                themeId = WatchMenuCache.read(context).themeId,
                activeIcon = WatchMenuCache.read(context).activeIcon,
                activeIconPath = WatchMenuCache.read(context).activeIconPath
            )
        }
        return try {
            val obj = JSONObject(raw)
            val spans = mutableListOf<WatchArcSpan>()
            val arr = obj.optJSONArray("arc_spans")
            if (arr != null) {
                for (i in 0 until arr.length()) {
                    val item = arr.optJSONObject(i) ?: continue
                    spans.add(
                        WatchArcSpan(
                            startFrac = item.optDouble("s", 0.0).toFloat(),
                            endFrac = item.optDouble("e", 0.0).toFloat(),
                            colorHex = item.optString("c", "#6C63FF"),
                            isActive = item.optBoolean("active", false),
                            isPast = item.optBoolean("past", false)
                        )
                    )
                }
            }
            val savedBat = obj.optInt("battery_pct", -1)
            val title = obj.optString("active_title", "Kronis Ready")
            val cachedUi = WatchMenuCache.read(context)
            WatchFaceSnapshot(
                activeTitle = title,
                activeColorHex = obj.optString("active_color", "#6C63FF"),
                activeStartMs = obj.optLong("active_start_ms", 0L),
                dailySteps = obj.optLong("daily_steps", 0L),
                dailyKcal = obj.optDouble("daily_kcal", 0.0),
                hrBpm = obj.optDouble("hr_bpm", 0.0),
                batteryPct = if (savedBat >= 0) savedBat else readDeviceBattery(context),
                gpsMode = obj.optString("gps_mode", "idle"),
                staticZone = obj.optString("static_zone", ""),
                pendingAlertTitle = obj.optString("pending_alert_title", ""),
                syncOk = obj.optBoolean("sync_ok", false),
                sunriseFrac = obj.optDouble("sunrise_frac", 6.25 / 24.0).toFloat(),
                sunsetFrac = obj.optDouble("sunset_frac", 17.75 / 24.0).toFloat(),
                arcSpans = spans,
                updatedAtMs = obj.optLong("updated_at_ms", 0L),
                themeId = obj.optString("theme_id", "").ifEmpty { cachedUi.themeId },
                activeIcon = WatchMaterialIcons.resolveName(
                    obj.optString("active_icon", "").ifEmpty { cachedUi.activeIcon },
                    title
                ),
                activeIconPath = obj.optString("active_icon_path", "").ifEmpty { cachedUi.activeIconPath }
            )
        } catch (_: Exception) {
            val cachedUi = WatchMenuCache.read(context)
            WatchFaceSnapshot(
                activeTitle = "Kronis",
                activeColorHex = "#6C63FF",
                activeStartMs = 0L,
                dailySteps = 0L,
                dailyKcal = 0.0,
                hrBpm = 0.0,
                batteryPct = readDeviceBattery(context),
                gpsMode = "idle",
                staticZone = "",
                pendingAlertTitle = "",
                syncOk = false,
                sunriseFrac = 6.25f / 24f,
                sunsetFrac = 17.75f / 24f,
                arcSpans = emptyList(),
                updatedAtMs = 0L,
                themeId = cachedUi.themeId,
                activeIcon = cachedUi.activeIcon,
                activeIconPath = cachedUi.activeIconPath
            )
        }
    }

    /**
     * Fetches the current WatchFaceSnapshot cleanly off the caller thread, pulling a fresh
     * Hub hint envelope from :11210 if local state is missing or older than 45s.
     */
    fun loadFreshAsync(context: Context, onReady: (WatchFaceSnapshot) -> Unit) {
        val appCtx = context.applicationContext
        val current = load(appCtx)
        val now = System.currentTimeMillis()
        val cachedUi = WatchMenuCache.read(appCtx)
        val isStale = current.updatedAtMs == 0L ||
            (now - current.updatedAtMs) > 45_000L ||
            current.arcSpans.isEmpty() ||
            current.themeId != cachedUi.themeId

        if (!isStale || (now - lastHubPullAttemptMs) < 15_000L) {
            onReady(current)
            return
        }

        lastHubPullAttemptMs = now
        syncExecutor.execute {
            val snap = try {
                HubSender.init(appCtx)
                val cfg = HubConfig.load(appCtx)
                val ping = JSONObject().apply {
                    put("ts_ms", System.currentTimeMillis())
                    put("kind", "watchface_ping")
                    put("value", 1.0)
                }
                val ack = HubSender.sendEventsWithAck(cfg, listOf(ping), appCtx)
                if (ack.ok && ack.alertJson != null) {
                    WatchMenuCache.updateFromHubReply(appCtx, ack.alertJson)
                    val ui = WatchMenuCache.read(appCtx)
                    val allowBlock = ui.localSwitchTsMs == 0L ||
                        ack.alertJson.optLong("active_start_ms", 0L) >= ui.localSwitchTsMs
                    updateFromCollector(
                        context = appCtx,
                        hrBpm = null,
                        batteryPct = readDeviceBattery(appCtx).takeIf { it >= 0 },
                        localStepsDelta = 0L,
                        gpsMode = if (ack.alertJson.optBoolean("gps_suppressed", false)) {
                            ack.alertJson.optString("static_zone", "static").ifEmpty { "static" }
                        } else if (ack.alertJson.optBoolean("phone_gps_active", false)) {
                            "phone_gps"
                        } else {
                            "sync"
                        },
                        syncOk = true,
                        hubReply = ack.alertJson,
                        broadcastComplications = false,
                        allowBlockOverwrite = allowBlock
                    )
                    load(appCtx)
                } else {
                    current
                }
            } catch (_: Exception) {
                current
            }
            onReady(snap)
        }
    }

    fun applyOptimisticBlock(
        context: Context,
        title: String,
        colorHex: String,
        icon: String,
        iconPath: String,
        startMs: Long
    ) {
        val appCtx = context.applicationContext
        val current = load(appCtx)
        val cal = java.util.Calendar.getInstance().apply { timeInMillis = startMs }
        val nowFrac = ((cal.get(java.util.Calendar.HOUR_OF_DAY) * 60 +
            cal.get(java.util.Calendar.MINUTE)) / 1440f).coerceIn(0f, 1f)
        val updatedSpans = JSONArray()
        for (sp in current.arcSpans) {
            val endVal = if (sp.isActive && !sp.isPast && nowFrac > sp.startFrac) nowFrac else sp.endFrac
            updatedSpans.put(JSONObject().apply {
                put("s", sp.startFrac.toDouble())
                put("e", endVal.toDouble())
                put("c", sp.colorHex)
                put("active", false)
                put("past", sp.isPast)
            })
        }
        updatedSpans.put(JSONObject().apply {
            put("s", nowFrac.toDouble())
            put("e", maxOf(nowFrac + 0.008f, nowFrac).coerceAtMost(1f).toDouble())
            put("c", colorHex)
            put("active", true)
            put("past", false)
        })

        val nextJson = JSONObject().apply {
            put("active_title", title)
            put("active_color", colorHex)
            put("active_icon", icon)
            put("active_icon_path", iconPath)
            put("active_start_ms", startMs)
            put("daily_steps", current.dailySteps)
            put("daily_kcal", current.dailyKcal)
            put("hr_bpm", current.hrBpm)
            put("battery_pct", current.batteryPct)
            put("gps_mode", current.gpsMode)
            put("static_zone", current.staticZone)
            put("pending_alert_title", "")
            put("sync_ok", false)
            put("sunrise_frac", current.sunriseFrac.toDouble())
            put("sunset_frac", current.sunsetFrac.toDouble())
            put("arc_spans", updatedSpans)
            put("theme_id", current.themeId)
            put("updated_at_ms", System.currentTimeMillis())
        }

        appCtx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_JSON, nextJson.toString())
            .apply()
        lastPushedStateKey = ""
        lastComplicationPushMs = 0L
        requestAllComplicationUpdates(appCtx)
    }

    fun updateFromCollector(
        context: Context,
        hrBpm: Double?,
        batteryPct: Int?,
        localStepsDelta: Long,
        gpsMode: String,
        syncOk: Boolean,
        hubReply: JSONObject?,
        broadcastComplications: Boolean = true,
        allowBlockOverwrite: Boolean = true
    ) {
        val current = load(context)
        val arr = hubReply?.optJSONArray("arc_summary")
        val nextJson = JSONObject().apply {
            val activeTitle = if (allowBlockOverwrite) {
                hubReply?.optString("active_title", "")?.ifEmpty { current.activeTitle }
                    ?: current.activeTitle
            } else {
                current.activeTitle
            }
            val activeColor = if (allowBlockOverwrite) {
                hubReply?.optString("active_color", "")?.ifEmpty { current.activeColorHex }
                    ?: current.activeColorHex
            } else {
                current.activeColorHex
            }
            val activeStart = if (allowBlockOverwrite) {
                hubReply?.optLong("active_start_ms", current.activeStartMs)
                    ?: current.activeStartMs
            } else {
                current.activeStartMs
            }

            val hubSteps = hubReply?.optLong("daily_steps", -1L) ?: -1L
            val nextSteps = if (hubSteps >= 0L) hubSteps else (current.dailySteps + localStepsDelta)
            val hubKcal = hubReply?.optDouble("daily_kcal", -1.0) ?: -1.0
            val nextKcal = if (hubKcal >= 0.0) {
                hubKcal
            } else {
                current.dailyKcal + (localStepsDelta.coerceAtLeast(0L) * 0.04)
            }
            val hubHr = hubReply?.optDouble("latest_hr_bpm", 0.0) ?: 0.0
            val nextHr = when {
                hrBpm != null && hrBpm > 0.0 -> hrBpm
                hubHr > 0.0 -> hubHr
                else -> current.hrBpm
            }

            put("active_title", activeTitle)
            put("active_color", activeColor)
            put("active_start_ms", activeStart)
            put("daily_steps", nextSteps)
            put("daily_kcal", nextKcal)
            put("hr_bpm", nextHr)
            put("battery_pct", batteryPct ?: current.batteryPct)
            put("gps_mode", gpsMode)
            put("static_zone", hubReply?.optString("static_zone", "") ?: current.staticZone)
            val alertTitle = hubReply?.optString("inference_id", "")?.let { inf ->
                if (inf.isNotEmpty()) hubReply.optString("title", hubReply.optString("label", "")) else ""
            } ?: ""
            put("pending_alert_title", alertTitle)
            put("sync_ok", syncOk)
            val sr = hubReply?.optDouble("sunrise_frac", -1.0) ?: -1.0
            val ss = hubReply?.optDouble("sunset_frac", -1.0) ?: -1.0
            put("sunrise_frac", if (sr in 0.0..1.0) sr else current.sunriseFrac.toDouble())
            put("sunset_frac", if (ss in 0.0..1.0) ss else current.sunsetFrac.toDouble())

            if (allowBlockOverwrite && arr != null && arr.length() > 0) {
                put("arc_spans", arr)
            } else {
                val kept = JSONArray()
                for (sp in current.arcSpans) {
                    kept.put(JSONObject().apply {
                        put("s", sp.startFrac.toDouble())
                        put("e", sp.endFrac.toDouble())
                        put("c", sp.colorHex)
                        put("active", sp.isActive)
                        put("past", sp.isPast)
                    })
                }
                put("arc_spans", kept)
            }
            val themeFromHub = hubReply?.optString("active_theme", "")?.trim()?.lowercase().orEmpty()
            val nextThemeId = themeFromHub.ifEmpty {
                WatchMenuCache.read(context).themeId.ifEmpty { current.themeId }
            }
        val activeIconPath = if (hubReply == null || hubReply.isNull("active_icon_path")) "" else {
            hubReply.optString("active_icon_path", "").trim().let { if (it == "null") "" else it }
        }
        val iconFromHub = if (allowBlockOverwrite) {
            hubReply?.takeIf { !it.isNull("active_icon") }?.optString("active_icon", "")?.trim()?.lowercase().orEmpty()
        } else ""
        val iconPathFromHub = if (allowBlockOverwrite) activeIconPath else ""
            val nextIcon = WatchMaterialIcons.resolveName(
                iconFromHub.ifEmpty { WatchMenuCache.read(context).activeIcon.ifEmpty { current.activeIcon } },
                activeTitle
            )
            val nextIconPath = when {
                iconPathFromHub.isNotEmpty() -> iconPathFromHub
                iconFromHub.isNotEmpty() -> ""
                else -> WatchMenuCache.read(context).activeIconPath.ifEmpty { current.activeIconPath }
            }
            put("theme_id", nextThemeId)
            put("active_icon", nextIcon)
            put("active_icon_path", nextIconPath)
            put("updated_at_ms", System.currentTimeMillis())
        }

        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_JSON, nextJson.toString())
            .apply()

        if (!broadcastComplications) return

        val nowPush = System.currentTimeMillis()
        val activeStartVal = nextJson.optLong("active_start_ms", 0L)
        val durationBucket = if (activeStartVal > 0L) (nowPush - activeStartVal) / 300_000L else 0L
        val pushKey = buildString {
            append(nextJson.optString("theme_id"))
            append('|')
            append(nextJson.optString("active_icon"))
            append('|')
            append(nextJson.optString("active_icon_path").hashCode())
            append('|')
            append(nextJson.optString("active_color"))
            append('|')
            append(nextJson.optString("active_title"))
            append('|')
            append(durationBucket)
            append('|')
            append(nextJson.optString("gps_mode"))
            append('|')
            append(nextJson.optString("static_zone"))
            append('|')
            append(nextJson.optString("pending_alert_title"))
            append('|')
            append(nextJson.optLong("daily_steps") / 15L)
            append('|')
            append(nextJson.optDouble("daily_kcal", 0.0).toInt())
            append('|')
            append(nextJson.optDouble("hr_bpm").toInt())
            append('|')
            append(nextJson.optJSONArray("arc_spans")?.length() ?: 0)
        }
        if (pushKey == lastPushedStateKey && (nowPush - lastComplicationPushMs) < 300_000L) {
            return
        }
        lastPushedStateKey = pushKey
        lastComplicationPushMs = nowPush

        requestAllComplicationUpdates(context)
    }

    /**
     * Immediately mirrors fresh UI fields (theme_id, active block title/color/icon, arc_summary)
     * from any hub reply received by MainActivity or CollectorService into WatchFaceState so
     * watchface complications stay synchronized with the watch app without waiting for a log flush.
     */
    fun syncUiFieldsFromHub(
        context: Context,
        hubReply: JSONObject?,
        allowBlockOverwrite: Boolean = true
    ) {
        if (hubReply == null) return
        val current = load(context)
        updateFromCollector(
            context = context,
            hrBpm = null,
            batteryPct = null,
            localStepsDelta = 0L,
            gpsMode = current.gpsMode,
            syncOk = true,
            hubReply = hubReply,
            broadcastComplications = true,
            allowBlockOverwrite = allowBlockOverwrite
        )
    }

    fun requestAllComplicationUpdates(context: Context) {
        val appCtx = context.applicationContext
        appCtx.sendBroadcast(
            Intent(ACTION_WATCHFACE_UPDATE).setPackage(appCtx.packageName)
        )
        for (cls in listOf(
            KronisActiveBlockComplicationService::class.java,
            KronisFitnessComplicationService::class.java,
            KronisHeartRateComplicationService::class.java,
            KronisTimelineRingComplicationService::class.java
        )) {
            try {
                ComplicationDataSourceUpdateRequester.create(
                    appCtx,
                    ComponentName(appCtx, cls)
                ).requestUpdateAll()
            } catch (_: Exception) {
            }
        }
    }

    private fun readDeviceBattery(context: Context): Int {
        return try {
            val bm = context.getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
            bm?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)?.takeIf { it in 0..100 } ?: -1
        } catch (_: Exception) {
            -1
        }
    }
}
