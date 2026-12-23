package org.dr42.kronis

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.database.sqlite.SQLiteDatabase
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.os.SystemClock
import android.view.View
import android.widget.RemoteViews
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

class KronisWidgetProvider : AppWidgetProvider() {

    companion object {
        const val API_BASE = "http://127.0.0.1:11214"
        const val ACTION_REFRESH = "org.dr42.kronis.WIDGET_REFRESH"
        const val ACTION_SWITCH = "org.dr42.kronis.WIDGET_SWITCH"
        const val ACTION_RESOLVE = "org.dr42.kronis.WIDGET_RESOLVE"
        const val EXTRA_LABEL = "kronis_label"
        const val EXTRA_INFERENCE_ID = "kronis_id"
        const val EXTRA_ACCEPT = "kronis_accept"
        const val EXTRA_ACTION = "kronis_action"
        const val EXTRA_INTERNAL_SECRET = "kronis_internal_secret"

        private val executor = Executors.newSingleThreadExecutor()

        @Volatile
        private var cachedAppContext: Context? = null

        @Volatile
        private var lastRenderSignature: String? = null

        fun initContext(context: Context) {
            cachedAppContext = context.applicationContext
        }

        fun hasPlacedWidgets(context: Context): Boolean {
            return try {
                val appContext = context.applicationContext
                val manager = AppWidgetManager.getInstance(appContext)
                manager.getAppWidgetIds(ComponentName(appContext, KronisWidgetProvider::class.java)).isNotEmpty()
            } catch (_: Throwable) {
                false
            }
        }

        fun getOrCreateInternalAuthSecret(context: Context): String {
            val prefs = context.applicationContext.getSharedPreferences("kronis_internal_auth", Context.MODE_PRIVATE)
            val existing = prefs.getString("intent_secret", null)
            if (!existing.isNullOrEmpty() && existing.length >= 32) {
                return existing
            }
            val bytes = ByteArray(24)
            java.security.SecureRandom().nextBytes(bytes)
            val generated = bytes.joinToString("") { "%02x".format(it) }
            prefs.edit().putString("intent_secret", generated).apply()
            return generated
        }

        private fun readLocalIpcToken(context: Context?): String? {
            val ctx = context ?: cachedAppContext ?: return null
            val appCtx = ctx.applicationContext
            val candidates = listOf(
                File(appCtx.applicationInfo.dataDir, "local_ipc.token"),
                File(appCtx.filesDir, "local_ipc.token")
            ).filter { it.exists() && it.length() >= 32 }
            val newest = candidates.maxByOrNull { it.lastModified() } ?: return null
            return try {
                newest.readText().trim().takeIf { it.length >= 32 }
            } catch (_: Throwable) {
                null
            }
        }

        private val DEFAULT_CHIPS = listOf(
            QuickChip("coding", "Coding", "#22C55E"),
            QuickChip("study.pathology", "Pathology", "#6C63FF"),
            QuickChip("clinical.microscopy", "Micro", "#B0483D"),
            QuickChip("break.rest", "Rest", "#84CC16")
        )

        fun refreshAllWidgets(context: Context) {
            val appContext = context.applicationContext
            initContext(appContext)
            val manager = AppWidgetManager.getInstance(appContext)
            val ids = manager.getAppWidgetIds(ComponentName(appContext, KronisWidgetProvider::class.java))
            if (ids.isEmpty()) return
            executor.execute {
                val state = fetchWidgetState(appContext)
                renderIfChanged(appContext, manager, ids, state)
            }
        }

        fun refreshWidgetsFromJson(context: Context, rawJson: String) {
            val appContext = context.applicationContext
            initContext(appContext)
            val manager = AppWidgetManager.getInstance(appContext)
            val ids = manager.getAppWidgetIds(ComponentName(appContext, KronisWidgetProvider::class.java))
            if (ids.isEmpty()) return
            executor.execute {
                val state = parseJsonState(rawJson) ?: readOfflineSqliteFallback(appContext)
                renderIfChanged(appContext, manager, ids, state)
            }
        }

        private fun renderIfChanged(
            appContext: Context,
            manager: AppWidgetManager,
            ids: IntArray,
            state: WidgetState
        ) {
            val minuteBucket = state.nowMs / 60_000L
            val sig = buildString {
                append(state.online).append('|')
                append(state.zone).append('|')
                append(state.priorityDevice).append('|')
                append(state.hrBpm?.toInt()).append('|')
                append(state.activeBlock?.activityType).append('|')
                append(state.activeBlock?.startMs).append('|')
                append(state.pendingAlert?.inferenceId).append('|')
                append(state.arcSegments.size).append('|')
                append(state.dailySteps).append('|')
                append(state.dailyKcal.toInt()).append('|')
                append(state.staticZone).append('|')
                append(minuteBucket)
            }
            if (sig == lastRenderSignature) return
            lastRenderSignature = sig
            val views = buildRemoteViews(appContext, state)
            for (id in ids) {
                manager.updateAppWidget(id, views)
            }
        }

        fun httpCall(method: String, pathAndQuery: String): String? {
            var conn: HttpURLConnection? = null
            return try {
                val token = readLocalIpcToken(cachedAppContext)
                conn = (URL(API_BASE + pathAndQuery).openConnection() as HttpURLConnection).apply {
                    requestMethod = method
                    connectTimeout = 900
                    readTimeout = 1500
                    doInput = true
                    if (!token.isNullOrEmpty()) {
                        setRequestProperty("Authorization", "Bearer $token")
                    }
                }
                val code = conn.responseCode
                if (code in 200..299) {
                    conn.inputStream.bufferedReader().use { it.readText() }
                } else {
                    null
                }
            } catch (_: Throwable) {
                null
            } finally {
                conn?.disconnect()
            }
        }

        private fun fetchWidgetState(context: Context): WidgetState {
            val raw = httpCall("GET", "/status")
            if (raw != null) {
                parseJsonState(raw)?.let { return it }
            }
            return readOfflineSqliteFallback(context)
        }

        private fun parseJsonState(raw: String): WidgetState? {
            return try {
                val root = JSONObject(raw)
                val nowMs = root.optLong("now_ms", System.currentTimeMillis())
                val zone = root.optString("location_zone", "desk")
                val priority = root.optString("priority_device_name", "")
                val hr = if (root.isNull("latest_hr_bpm")) null else root.optDouble("latest_hr_bpm")

                val blockObj = root.optJSONObject("active_block")
                val activeBlock = if (blockObj != null) {
                    ActiveBlockState(
                        title = blockObj.optString("title", blockObj.optString("activity_type", "Active")),
                        activityType = blockObj.optString("activity_type", ""),
                        colorHex = blockObj.optString("color_hex", "#6C63FF"),
                        startMs = blockObj.optLong("start_ms", nowMs),
                        source = blockObj.optString("source", "")
                    )
                } else {
                    null
                }

                val alertObj = root.optJSONObject("pending_alert")
                val pendingAlert = if (alertObj != null) {
                    PendingAlertState(
                        inferenceId = alertObj.optString("inference_id", ""),
                        title = alertObj.optString("title", alertObj.optString("label", "")),
                        label = alertObj.optString("label", "")
                    )
                } else {
                    null
                }

                val chips = mutableListOf<QuickChip>()
                val arr = root.optJSONArray("quick_labels")
                if (arr != null) {
                    for (i in 0 until minOf(4, arr.length())) {
                        val item = arr.optJSONObject(i) ?: continue
                        val name = item.optString("name", "")
                        val label = shortenChipLabel(item.optString("label", name))
                        val color = item.optString("color_hex", "#6C63FF")
                        if (name.isNotEmpty()) {
                            chips.add(QuickChip(name, label, color))
                        }
                    }
                }

                val windowStart = root.optLong("window_start_ms", defaultMidnightMs(nowMs))
                val windowEnd = root.optLong("window_end_ms", windowStart + 86_400_000L)
                val sunriseFrac = root.optDouble("sunrise_frac", 6.25 / 24.0).toFloat()
                val sunsetFrac = root.optDouble("sunset_frac", 17.75 / 24.0).toFloat()

                val arcSegments = mutableListOf<ArcSeg>()
                val arcArr = root.optJSONArray("arc_blocks")
                if (arcArr != null) {
                    for (i in 0 until arcArr.length()) {
                        val obj = arcArr.optJSONObject(i) ?: continue
                        val start = obj.optLong("start_ms", 0L)
                        val end = if (obj.isNull("end_ms")) null else obj.optLong("end_ms")
                        arcSegments.add(
                            ArcSeg(
                                colorHex = obj.optString("color_hex", "#6C63FF"),
                                startMs = start,
                                endMs = end
                            )
                        )
                    }
                }

                val dayBars = mutableListOf<DayBar>()
                val daysArr = root.optJSONArray("graph_days")
                if (daysArr != null) {
                    for (i in 0 until daysArr.length()) {
                        val dObj = daysArr.optJSONObject(i) ?: continue
                        val segs = mutableListOf<DayBarSlice>()
                        val segArr = dObj.optJSONArray("segments")
                        if (segArr != null) {
                            for (j in 0 until segArr.length()) {
                                val sObj = segArr.optJSONObject(j) ?: continue
                                segs.add(
                                    DayBarSlice(
                                        colorHex = sObj.optString("color_hex", "#6C63FF"),
                                        durationMs = sObj.optLong("duration_ms", 0L)
                                    )
                                )
                            }
                        }
                        dayBars.add(
                            DayBar(
                                dayLabel = dObj.optString("day_label", ""),
                                totalMs = dObj.optLong("total_ms", 0L),
                                segments = segs
                            )
                        )
                    }
                }

                val slices = mutableListOf<GraphSlice>()
                val sliceArr = root.optJSONArray("graph_breakdown")
                if (sliceArr != null) {
                    for (i in 0 until minOf(4, sliceArr.length())) {
                        val sObj = sliceArr.optJSONObject(i) ?: continue
                        slices.add(
                            GraphSlice(
                                label = shortenChipLabel(sObj.optString("label", "")),
                                colorHex = sObj.optString("color_hex", "#6C63FF"),
                                durationMs = sObj.optLong("duration_ms", 0L)
                            )
                        )
                    }
                }

                WidgetState(
                    online = root.optBoolean("online", true),
                    nowMs = nowMs,
                    zone = zone,
                    priorityDevice = priority,
                    hrBpm = hr,
                    activeBlock = activeBlock,
                    pendingAlert = pendingAlert,
                    chips = if (chips.size == 4) chips else DEFAULT_CHIPS,
                    windowStartMs = windowStart,
                    windowEndMs = windowEnd,
                    sunriseFrac = sunriseFrac,
                    sunsetFrac = sunsetFrac,
                    arcSegments = arcSegments,
                    dayBars = dayBars,
                    graphBreakdown = slices,
                    dailySteps = root.optLong("daily_steps", 0L),
                    dailyKcal = root.optDouble("daily_kcal", 0.0),
                    staticZone = if (root.isNull("static_zone")) "" else root.optString("static_zone", "")
                )
            } catch (_: Throwable) {
                null
            }
        }

        private fun readOfflineSqliteFallback(context: Context): WidgetState {
            val nowMs = System.currentTimeMillis()
            val candidates = listOf(
                File(context.applicationInfo.dataDir, "kronis.db"),
                File(context.filesDir, "kronis.db")
            )
            val dbFile = candidates.firstOrNull { it.exists() }
            var activeBlock: ActiveBlockState? = null
            var pendingAlert: PendingAlertState? = null
            val windowStart = defaultMidnightMs(nowMs)
            val windowEnd = windowStart + 86_400_000L
            val weekStart = windowStart - 6L * 86_400_000L
            val arcSegments = mutableListOf<ArcSeg>()
            val weekBlocks = mutableListOf<Triple<String, Long, Long?>>()

            if (dbFile != null) {
                var db: SQLiteDatabase? = null
                try {
                    db = SQLiteDatabase.openDatabase(
                        dbFile.absolutePath,
                        null,
                        SQLiteDatabase.OPEN_READONLY or SQLiteDatabase.NO_LOCALIZED_COLLATORS
                    )
                    db.rawQuery(
                        "SELECT payload FROM nodes WHERE kind='TimeBlock' AND space='private' AND deleted=0 AND json_extract(payload, '$.end_ms') IS NULL ORDER BY CAST(json_extract(payload, '$.start_ms') AS INTEGER) DESC LIMIT 1",
                        null
                    ).use { cursor ->
                        if (cursor.moveToFirst()) {
                            val payload = JSONObject(cursor.getString(0))
                            val act = payload.optString("activity_type", "Active")
                            activeBlock = ActiveBlockState(
                                title = formatActivityTitle(act),
                                activityType = act,
                                colorHex = colorForActivity(act),
                                startMs = payload.optLong("start_ms", nowMs),
                                source = payload.optString("source", "sqlite")
                            )
                        }
                    }
                    db.rawQuery(
                        "SELECT payload FROM nodes WHERE kind='TimeBlock' AND space='private' AND deleted=0 AND CAST(json_extract(payload, '$.start_ms') AS INTEGER) < ? AND (json_extract(payload, '$.end_ms') IS NULL OR CAST(json_extract(payload, '$.end_ms') AS INTEGER) > ?) ORDER BY CAST(json_extract(payload, '$.start_ms') AS INTEGER) ASC",
                        arrayOf(windowEnd.toString(), weekStart.toString())
                    ).use { cursor ->
                        while (cursor.moveToNext()) {
                            val payload = JSONObject(cursor.getString(0))
                            val act = payload.optString("activity_type", "coding")
                            val s = payload.optLong("start_ms", 0L)
                            val e = if (payload.isNull("end_ms")) null else payload.optLong("end_ms")
                            weekBlocks.add(Triple(act, s, e))
                            if ((e == null || e > windowStart) && s < windowEnd) {
                                arcSegments.add(ArcSeg(colorForActivity(act), s, e))
                            }
                        }
                    }
                } catch (_: Throwable) {
                    // Leave null fallback cleanly if DB cannot be opened while cold.
                } finally {
                    try {
                        db?.close()
                    } catch (_: Throwable) {
                    }
                }
            }

            val dayBars = buildFallbackDayBars(weekStart, nowMs, weekBlocks)
            val slices = buildFallbackBreakdown(weekStart, nowMs, weekBlocks)

            val alertFiles = listOf(
                File(context.applicationInfo.dataDir, "pending_alert.json"),
                File(context.filesDir, "pending_alert.json")
            )
            val alertFile = alertFiles.firstOrNull { it.exists() }
            if (alertFile != null) {
                try {
                    val obj = JSONObject(alertFile.readText())
                    val id = obj.optString("inference_id", "")
                    if (id.isNotEmpty()) {
                        pendingAlert = PendingAlertState(
                            inferenceId = id,
                            title = obj.optString("title", obj.optString("label", "")),
                            label = obj.optString("label", "")
                        )
                    }
                } catch (_: Throwable) {
                }
            }

            return WidgetState(
                online = false,
                nowMs = nowMs,
                zone = "offline",
                priorityDevice = "",
                hrBpm = null,
                activeBlock = activeBlock,
                pendingAlert = pendingAlert,
                chips = DEFAULT_CHIPS,
                windowStartMs = windowStart,
                windowEndMs = windowEnd,
                sunriseFrac = (6.25 / 24.0).toFloat(),
                sunsetFrac = (17.75 / 24.0).toFloat(),
                arcSegments = arcSegments,
                dayBars = dayBars,
                graphBreakdown = slices,
                dailySteps = 0L,
                dailyKcal = 0.0,
                staticZone = ""
            )
        }

        private fun buildRemoteViews(context: Context, state: WidgetState): RemoteViews {
            val views = RemoteViews(context.packageName, R.layout.kronis_widget)

            // Header click launches/brings Kronis to foreground
            val openAppIntent = Intent(context, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            }
            val openPending = PendingIntent.getActivity(
                context,
                100,
                openAppIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            views.setOnClickPendingIntent(R.id.kronis_header, openPending)
            views.setOnClickPendingIntent(R.id.kronis_block_card, openPending)
            views.setOnClickPendingIntent(R.id.kronis_charts_card, openPending)
            views.setImageViewBitmap(R.id.kronis_arc_img, renderArcBitmap(state))
            views.setImageViewBitmap(R.id.kronis_graph_img, renderGraphBitmap(state))

            // Refresh button
            val refreshIntent = Intent(context, KronisWidgetProvider::class.java).apply {
                action = ACTION_REFRESH
            }
            val refreshPending = PendingIntent.getBroadcast(
                context,
                101,
                refreshIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            views.setOnClickPendingIntent(R.id.kronis_btn_refresh, refreshPending)

            // Status pill & meta telemetry
            if (state.online) {
                views.setTextViewText(R.id.kronis_status_pill, "LIVE")
                views.setTextColor(R.id.kronis_status_pill, Color.parseColor("#22C55E"))
            } else {
                views.setTextViewText(R.id.kronis_status_pill, "COLD")
                views.setTextColor(R.id.kronis_status_pill, Color.parseColor("#8D94A5"))
            }

            val metaParts = mutableListOf<String>()
            if (state.zone.isNotEmpty() && state.zone != "offline") {
                metaParts.add(state.zone)
            }
            if (state.dailySteps > 0L) {
                metaParts.add("${state.dailySteps} st")
            }
            if (state.dailyKcal >= 1.0) {
                metaParts.add("${state.dailyKcal.toInt()} kcal")
            }
            if (state.hrBpm != null && state.hrBpm > 0) {
                metaParts.add("${state.hrBpm.toInt()} bpm")
            }
            if (state.staticZone.isNotEmpty()) {
                metaParts.add("Static:${state.staticZone}")
            } else if (state.priorityDevice.isNotEmpty()) {
                metaParts.add("★ ${state.priorityDevice}")
            }
            views.setTextViewText(
                R.id.kronis_meta,
                if (metaParts.isEmpty()) (if (state.online) "synced" else "tap to open") else metaParts.joinToString(" · ")
            )

            // Active block & live Chronometer
            val block = state.activeBlock
            if (block != null) {
                val accent = parseSafeColor(block.colorHex, "#6C63FF")
                views.setInt(R.id.kronis_block_bar, "setBackgroundColor", accent)
                views.setTextViewText(R.id.kronis_block_title, block.title)

                val startClock = SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(block.startMs))
                val src = if (block.source.isNotEmpty()) " · ${block.source}" else ""
                views.setTextViewText(R.id.kronis_block_sub, "$startClock$src")

                val elapsedMs = max(0L, state.nowMs - block.startMs)
                val baseElapsed = SystemClock.elapsedRealtime() - elapsedMs
                views.setViewVisibility(R.id.kronis_timer, View.VISIBLE)
                views.setViewVisibility(R.id.kronis_idle_label, View.GONE)
                views.setChronometer(R.id.kronis_timer, baseElapsed, null, true)
            } else {
                views.setInt(R.id.kronis_block_bar, "setBackgroundColor", Color.parseColor("#2E2E38"))
                views.setTextViewText(R.id.kronis_block_title, "No Active Block")
                views.setTextViewText(R.id.kronis_block_sub, "Tap a preset below to start")
                views.setViewVisibility(R.id.kronis_timer, View.GONE)
                views.setViewVisibility(R.id.kronis_idle_label, View.VISIBLE)
                views.setChronometer(R.id.kronis_timer, SystemClock.elapsedRealtime(), null, false)
            }

            // Pending confirmation banner
            val alert = state.pendingAlert
            if (alert != null && alert.inferenceId.isNotEmpty()) {
                views.setViewVisibility(R.id.kronis_alert_box, View.VISIBLE)
                views.setTextViewText(R.id.kronis_alert_text, "Switch → ${alert.title}?")

                val acceptIntent = Intent(context, KronisWidgetProvider::class.java).apply {
                    action = ACTION_RESOLVE
                    putExtra(EXTRA_INFERENCE_ID, alert.inferenceId)
                    putExtra(EXTRA_ACCEPT, true)
                }
                val rejectIntent = Intent(context, KronisWidgetProvider::class.java).apply {
                    action = ACTION_RESOLVE
                    putExtra(EXTRA_INFERENCE_ID, alert.inferenceId)
                    putExtra(EXTRA_ACCEPT, false)
                }
                views.setOnClickPendingIntent(
                    R.id.kronis_btn_accept,
                    PendingIntent.getBroadcast(
                        context,
                        201,
                        acceptIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                    )
                )
                views.setOnClickPendingIntent(
                    R.id.kronis_btn_reject,
                    PendingIntent.getBroadcast(
                        context,
                        202,
                        rejectIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                    )
                )
            } else {
                views.setViewVisibility(R.id.kronis_alert_box, View.GONE)
            }

            // Quick switch chips
            val chipIds = intArrayOf(
                R.id.kronis_chip_0,
                R.id.kronis_chip_1,
                R.id.kronis_chip_2,
                R.id.kronis_chip_3
            )
            for (i in chipIds.indices) {
                val chip = state.chips.getOrElse(i) { DEFAULT_CHIPS[i] }
                val viewId = chipIds[i]
                views.setTextViewText(viewId, chip.label)
                val isCurrent = block != null && block.activityType.equals(chip.name, ignoreCase = true)
                views.setTextColor(
                    viewId,
                    if (isCurrent) parseSafeColor(chip.colorHex, "#6C63FF") else Color.parseColor("#E4E6EB")
                )
                val switchIntent = Intent(context, KronisWidgetProvider::class.java).apply {
                    action = ACTION_SWITCH
                    putExtra(EXTRA_LABEL, chip.name)
                }
                views.setOnClickPendingIntent(
                    viewId,
                    PendingIntent.getBroadcast(
                        context,
                        300 + i,
                        switchIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                    )
                )
            }

            return views
        }

        private fun shortenChipLabel(raw: String): String {
            return when {
                raw.contains("Pathology", ignoreCase = true) -> "Pathology"
                raw.contains("Microscop", ignoreCase = true) -> "Micro"
                else -> raw
            }
        }

        private fun formatActivityTitle(activityType: String): String {
            return when (activityType) {
                "coding" -> "Coding"
                "study.pathology" -> "Pathology Study"
                "clinical.microscopy" -> "Microscope"
                "study.anki" -> "Anki"
                "break.rest" -> "Rest"
                "workout" -> "Workout"
                else -> activityType.split('.').lastOrNull()
                    ?.replaceFirstChar { it.uppercase(Locale.getDefault()) }
                    ?: activityType
            }
        }

        private fun colorForActivity(activityType: String): String {
            return when (activityType) {
                "coding" -> "#22C55E"
                "study.pathology" -> "#6C63FF"
                "clinical.microscopy" -> "#B0483D"
                "study.anki" -> "#4F46E5"
                "break.rest" -> "#84CC16"
                "workout" -> "#16A34A"
                else -> "#6C63FF"
            }
        }

        private fun parseSafeColor(hex: String, fallback: String): Int {
            return try {
                Color.parseColor(if (hex.startsWith("#")) hex else "#$hex")
            } catch (_: Throwable) {
                Color.parseColor(fallback)
            }
        }

        private fun defaultMidnightMs(nowMs: Long): Long {
            val cal = Calendar.getInstance().apply {
                timeInMillis = nowMs
                set(Calendar.HOUR_OF_DAY, 0)
                set(Calendar.MINUTE, 0)
                set(Calendar.SECOND, 0)
                set(Calendar.MILLISECOND, 0)
            }
            return cal.timeInMillis
        }

        private fun buildFallbackDayBars(
            weekStart: Long,
            nowMs: Long,
            blocks: List<Triple<String, Long, Long?>>
        ): List<DayBar> {
            val dayFmt = SimpleDateFormat("EEE", Locale.getDefault())
            val out = mutableListOf<DayBar>()
            for (d in 0 until 7) {
                val ds = weekStart + d * 86_400_000L
                val de = min(ds + 86_400_000L, nowMs)
                val byAct = mutableMapOf<String, Long>()
                var total = 0L
                if (de > ds) {
                    for ((act, sRaw, eRaw) in blocks) {
                        val s = max(sRaw, ds)
                        val e = min(eRaw ?: nowMs, de)
                        if (e > s) {
                            val dur = e - s
                            total += dur
                            byAct[act] = (byAct[act] ?: 0L) + dur
                        }
                    }
                }
                val segs = byAct.entries
                    .sortedByDescending { it.value }
                    .map { DayBarSlice(colorForActivity(it.key), it.value) }
                out.add(DayBar(dayFmt.format(Date(ds)), total, segs))
            }
            return out
        }

        private fun buildFallbackBreakdown(
            weekStart: Long,
            nowMs: Long,
            blocks: List<Triple<String, Long, Long?>>
        ): List<GraphSlice> {
            val byAct = mutableMapOf<String, Long>()
            for ((act, sRaw, eRaw) in blocks) {
                val s = max(sRaw, weekStart)
                val e = min(eRaw ?: nowMs, nowMs)
                if (e > s) {
                    byAct[act] = (byAct[act] ?: 0L) + (e - s)
                }
            }
            return byAct.entries
                .sortedByDescending { it.value }
                .take(3)
                .map { GraphSlice(shortenChipLabel(formatActivityTitle(it.key)), colorForActivity(it.key), it.value) }
        }

        private fun renderArcBitmap(state: WidgetState): Bitmap {
            val w = 260
            val h = 148
            val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bmp)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG)

            // Header labels
            paint.style = Paint.Style.FILL
            paint.typeface = Typeface.MONOSPACE
            paint.textSize = 13f
            paint.color = Color.parseColor("#7A7A8C")
            canvas.drawText("24H ARC", 4f, 14f, paint)
            paint.textAlign = Paint.Align.RIGHT
            paint.color = Color.parseColor("#F59E0B")
            canvas.drawText("☀ 06:15", w - 4f, 14f, paint)
            paint.textAlign = Paint.Align.LEFT

            val cx = w / 2f
            val cy = h - 22f
            val r = min(w / 2f - 28f, h - 42f)
            val rect = RectF(cx - r, cy - r, cx + r, cy + r)

            // Base track
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 14f
            paint.strokeCap = Paint.Cap.BUTT
            paint.color = Color.parseColor("#262836")
            canvas.drawArc(rect, 180f, 180f, false, paint)

            val span = max(1L, state.windowEndMs - state.windowStartMs).toFloat()
            for (seg in state.arcSegments) {
                val rawEnd = seg.endMs ?: state.nowMs
                val s = max(seg.startMs, state.windowStartMs)
                val e = min(rawEnd, state.windowEndMs)
                if (e <= s) continue
                val startDeg = 180f + ((s - state.windowStartMs) / span) * 180f
                val sweepDeg = max(2f, ((e - s) / span) * 180f)
                paint.strokeWidth = if (seg.endMs == null) 16f else 14f
                paint.color = parseSafeColor(seg.colorHex, "#6C63FF")
                canvas.drawArc(rect, startDeg, sweepDeg, false, paint)
            }

            // 6h tick labels
            paint.style = Paint.Style.FILL
            paint.textSize = 12f
            paint.textAlign = Paint.Align.CENTER
            paint.color = Color.parseColor("#7A7A8C")
            val tickLabels = arrayOf("00", "06", "12", "18", "24")
            for (t in 0..4) {
                val rad = Math.toRadians(180.0 + t * 45.0)
                val tx = cx + (r + 17f) * cos(rad).toFloat()
                val ty = cy + (r + 17f) * sin(rad).toFloat() + 4f
                canvas.drawText(tickLabels[t], tx, ty, paint)
            }

            // Sunrise & sunset markers
            val riseRad = Math.toRadians(180.0 + state.sunriseFrac * 180.0)
            paint.color = Color.parseColor("#F59E0B")
            canvas.drawCircle(cx + (r - 13f) * cos(riseRad).toFloat(), cy + (r - 13f) * sin(riseRad).toFloat(), 3.5f, paint)
            val setRad = Math.toRadians(180.0 + state.sunsetFrac * 180.0)
            paint.color = Color.parseColor("#FB7185")
            canvas.drawCircle(cx + (r - 13f) * cos(setRad).toFloat(), cy + (r - 13f) * sin(setRad).toFloat(), 3.5f, paint)

            // Live NOW needle
            if (state.nowMs in state.windowStartMs..state.windowEndMs) {
                val nowRad = Math.toRadians(180.0 + ((state.nowMs - state.windowStartMs) / span) * 180.0)
                paint.style = Paint.Style.STROKE
                paint.strokeWidth = 2.8f
                paint.color = Color.parseColor("#A49FFF")
                val ix = cx + (r - 11f) * cos(nowRad).toFloat()
                val iy = cy + (r - 11f) * sin(nowRad).toFloat()
                val ox = cx + (r + 10f) * cos(nowRad).toFloat()
                val oy = cy + (r + 10f) * sin(nowRad).toFloat()
                canvas.drawLine(ix, iy, ox, oy, paint)
                paint.style = Paint.Style.FILL
                paint.color = Color.parseColor("#C4B5FD")
                canvas.drawCircle(ox, oy, 4f, paint)
            }

            // Center title
            paint.style = Paint.Style.FILL
            paint.textSize = 14f
            paint.typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
            paint.color = Color.parseColor("#E4E6EB")
            val centerText = (state.activeBlock?.title ?: "Idle").take(12)
            canvas.drawText(centerText, cx, cy - 4f, paint)

            return bmp
        }

        private fun renderGraphBitmap(state: WidgetState): Bitmap {
            val w = 260
            val h = 148
            val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bmp)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG)

            val totalWeekMs = state.dayBars.sumOf { it.totalMs }
            val weekLabel = if (totalWeekMs >= 3_600_000L) {
                String.format(Locale.US, "%.1fh · 7d", totalWeekMs / 3_600_000.0)
            } else {
                "${totalWeekMs / 60_000L}m · 7d"
            }

            paint.style = Paint.Style.FILL
            paint.typeface = Typeface.MONOSPACE
            paint.textSize = 13f
            paint.color = Color.parseColor("#7A7A8C")
            canvas.drawText("7D GRAPH", 4f, 14f, paint)
            paint.textAlign = Paint.Align.RIGHT
            paint.color = Color.parseColor("#A49FFF")
            canvas.drawText(weekLabel, w - 4f, 14f, paint)
            paint.textAlign = Paint.Align.LEFT

            val padTop = 26f
            val padBottom = 38f
            val plotH = h - padTop - padBottom

            // Grid lines
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 1f
            paint.color = Color.parseColor("#242838")
            for (g in 1..2) {
                val gy = padTop + plotH * (g / 3f)
                canvas.drawLine(4f, gy, w - 4f, gy, paint)
            }

            val days = state.dayBars
            if (days.isNotEmpty()) {
                val maxMs = max(3_600_000L, days.maxOf { it.totalMs }).toFloat()
                val colW = (w - 12f) / days.size
                val barW = max(12f, colW * 0.56f)
                val pts = mutableListOf<Pair<Float, Float>>()

                for (i in days.indices) {
                    val day = days[i]
                    val x = 6f + i * colW + (colW - barW) / 2f
                    var yCursor = padTop + plotH
                    paint.style = Paint.Style.FILL
                    for (seg in day.segments) {
                        val sh = (seg.durationMs / maxMs) * plotH
                        if (sh < 1.5f) continue
                        paint.color = parseSafeColor(seg.colorHex, "#6C63FF")
                        canvas.drawRect(x, yCursor - sh, x + barW, yCursor, paint)
                        yCursor -= sh
                    }
                    pts.add((x + barW / 2f) to yCursor)

                    paint.textAlign = Paint.Align.CENTER
                    paint.textSize = 11f
                    paint.color = if (i == days.lastIndex) Color.parseColor("#E4E6EB") else Color.parseColor("#6B6B80")
                    canvas.drawText(day.dayLabel.take(2), x + barW / 2f, padTop + plotH + 14f, paint)
                }

                // Trend overlay polyline
                if (pts.size > 1) {
                    paint.style = Paint.Style.STROKE
                    paint.strokeWidth = 2.2f
                    paint.color = Color.parseColor("#A49FFF")
                    for (i in 1 until pts.size) {
                        canvas.drawLine(pts[i - 1].first, pts[i - 1].second, pts[i].first, pts[i].second, paint)
                    }
                    paint.style = Paint.Style.FILL
                    paint.color = Color.parseColor("#E4E6EB")
                    for (pt in pts) {
                        canvas.drawCircle(pt.first, pt.second, 3f, paint)
                    }
                }
            }

            // Bottom breakdown pills (top 3 activities)
            paint.style = Paint.Style.FILL
            paint.textAlign = Paint.Align.LEFT
            paint.textSize = 11f
            var xOff = 6f
            for (slice in state.graphBreakdown.take(3)) {
                val hoursTxt = if (slice.durationMs >= 3_600_000L) {
                    String.format(Locale.US, "%.1fh", slice.durationMs / 3_600_000.0)
                } else {
                    "${slice.durationMs / 60_000L}m"
                }
                paint.color = parseSafeColor(slice.colorHex, "#6C63FF")
                canvas.drawCircle(xOff + 4f, h - 8f, 4f, paint)
                paint.color = Color.parseColor("#9494A8")
                canvas.drawText(hoursTxt, xOff + 11f, h - 4f, paint)
                xOff += 64f
            }

            return bmp
        }
    }

    override fun onEnabled(context: Context) {
        super.onEnabled(context)
        KronisDaemonService.ensureStarted(context.applicationContext)
    }

    override fun onUpdate(context: Context, appWidgetManager: AppWidgetManager, appWidgetIds: IntArray) {
        val pending = goAsync()
        val appContext = context.applicationContext
        KronisDaemonService.ensureStarted(appContext)
        executor.execute {
            try {
                val state = fetchWidgetState(appContext)
                for (id in appWidgetIds) {
                    appWidgetManager.updateAppWidget(id, buildRemoteViews(appContext, state))
                }
            } finally {
                pending.finish()
            }
        }
    }

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        val action = intent.action ?: return
        if (action != ACTION_REFRESH && action != ACTION_SWITCH && action != ACTION_RESOLVE) {
            return
        }

        val pending = goAsync()
        val appContext = context.applicationContext
        initContext(appContext)
        executor.execute {
            try {
                var parsedFromMutation: WidgetState? = null
                var needColdLaunch = false

                when (action) {
                    ACTION_SWITCH -> {
                        val label = intent.getStringExtra(EXTRA_LABEL) ?: ""
                        if (label.isNotEmpty()) {
                            val enc = URLEncoder.encode(label, "UTF-8")
                            val resp = httpCall("POST", "/switch?label=$enc")
                            if (resp != null) {
                                parsedFromMutation = parseJsonState(resp)
                            } else {
                                needColdLaunch = true
                                val launch = Intent(appContext, MainActivity::class.java).apply {
                                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                                    putExtra(EXTRA_ACTION, "switch")
                                    putExtra(EXTRA_LABEL, label)
                                    putExtra(EXTRA_INTERNAL_SECRET, getOrCreateInternalAuthSecret(appContext))
                                }
                                appContext.startActivity(launch)
                            }
                        }
                    }

                    ACTION_RESOLVE -> {
                        val id = intent.getStringExtra(EXTRA_INFERENCE_ID) ?: ""
                        val accept = intent.getBooleanExtra(EXTRA_ACCEPT, true)
                        if (id.isNotEmpty()) {
                            val enc = URLEncoder.encode(id, "UTF-8")
                            val resp = httpCall("POST", "/resolve?id=$enc&accept=$accept")
                            if (resp != null) {
                                parsedFromMutation = parseJsonState(resp)
                            } else {
                                needColdLaunch = true
                                val launch = Intent(appContext, MainActivity::class.java).apply {
                                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                                    putExtra(EXTRA_ACTION, "resolve")
                                    putExtra(EXTRA_INFERENCE_ID, id)
                                    putExtra(EXTRA_ACCEPT, accept)
                                    putExtra(EXTRA_INTERNAL_SECRET, getOrCreateInternalAuthSecret(appContext))
                                }
                                appContext.startActivity(launch)
                            }
                        }
                    }
                }

                if (!needColdLaunch) {
                    val state = parsedFromMutation ?: fetchWidgetState(appContext)
                    val manager = AppWidgetManager.getInstance(appContext)
                    val ids = manager.getAppWidgetIds(ComponentName(appContext, KronisWidgetProvider::class.java))
                    for (id in ids) {
                        manager.updateAppWidget(id, buildRemoteViews(appContext, state))
                    }
                }
            } finally {
                pending.finish()
            }
        }
    }
}

private data class QuickChip(
    val name: String,
    val label: String,
    val colorHex: String
)

private data class ActiveBlockState(
    val title: String,
    val activityType: String,
    val colorHex: String,
    val startMs: Long,
    val source: String
)

private data class PendingAlertState(
    val inferenceId: String,
    val title: String,
    val label: String
)

private data class ArcSeg(
    val colorHex: String,
    val startMs: Long,
    val endMs: Long?
)

private data class DayBarSlice(
    val colorHex: String,
    val durationMs: Long
)

private data class DayBar(
    val dayLabel: String,
    val totalMs: Long,
    val segments: List<DayBarSlice>
)

private data class GraphSlice(
    val label: String,
    val colorHex: String,
    val durationMs: Long
)

private data class WidgetState(
    val online: Boolean,
    val nowMs: Long,
    val zone: String,
    val priorityDevice: String,
    val hrBpm: Double?,
    val activeBlock: ActiveBlockState?,
    val pendingAlert: PendingAlertState?,
    val chips: List<QuickChip>,
    val windowStartMs: Long,
    val windowEndMs: Long,
    val sunriseFrac: Float,
    val sunsetFrac: Float,
    val arcSegments: List<ArcSeg>,
    val dayBars: List<DayBar>,
    val graphBreakdown: List<GraphSlice>,
    val dailySteps: Long,
    val dailyKcal: Double,
    val staticZone: String
)
