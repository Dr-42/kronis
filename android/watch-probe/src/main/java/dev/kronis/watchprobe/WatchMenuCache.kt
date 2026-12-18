package dev.kronis.watchprobe

import android.content.Context
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import org.json.JSONArray
import org.json.JSONObject

data class WatchQuickPick(
    val name: String,
    val label: String,
    val colorHex: String,
    val icon: String = "",
    val iconPath: String = "",
    val count: Int = 0
)

data class KronisWatchPalette(
    val id: String,
    val isLight: Boolean,
    val bg: Int,
    val surface: Int,
    val surface2: Int,
    val border: Int,
    val border2: Int,
    val text: Int,
    val text2: Int,
    val accent: Int,
    val accentDim: Int,
    val accentText: Int,
    val green: Int,
    val red: Int,
    val redDim: Int
)

data class WatchUiSnapshot(
    val menuMode: String,
    val themeId: String,
    val activeTitle: String,
    val activeColorHex: String,
    val activeIcon: String = "",
    val activeIconPath: String = "",
    val quickPicks: List<WatchQuickPick>,
    val activeStartMs: Long = 0L,
    val localSwitchTsMs: Long = 0L,
    val pendingSyncCount: Int = 0
)

object WatchMenuCache {
    private const val PREFS_NAME = "kronis_watch_ui_cache"
    private const val KEY_MENU_MODE = "watch_menu_mode"
    private const val KEY_THEME_ID = "active_theme"
    private const val KEY_ACTIVE_TITLE = "active_title"
    private const val KEY_ACTIVE_COLOR = "active_color"
    private const val KEY_ACTIVE_ICON = "active_icon"
    private const val KEY_ACTIVE_ICON_PATH = "active_icon_path"
    private const val KEY_ACTIVE_START_MS = "active_start_ms"
    private const val KEY_LOCAL_SWITCH_TS_MS = "local_switch_ts_ms"
    private const val KEY_PENDING_SYNC_COUNT = "pending_sync_count"
    private const val KEY_QUICK_PICKS = "watch_quick_picks"

    private val defaultQuickPicks = listOf(
        WatchQuickPick("coding", "Coding", "#22c55e", "code-tags", "", 0),
        WatchQuickPick("study.pathology", "Study Pathology", "#acfe0e", "flask", "", 0),
        WatchQuickPick("clinical.rounds", "Clinical Rounds", "#06b6d4", "stethoscope", "", 0),
        WatchQuickPick("clinical.microscopy", "Microscope", "#6c63ff", "microscope", "", 0),
        WatchQuickPick("reading.physical", "Physical Reading", "#f59e0b", "book-open-variant", "", 0),
        WatchQuickPick("workout", "Workout", "#ef4444", "dumbbell", "", 0),
        WatchQuickPick("sleep", "Sleep", "#1e3a8a", "sleep", "", 0),
        WatchQuickPick("break.rest", "Rest", "#84cc16", "coffee", "", 0)
    )

    private fun c(hex: String): Int = Color.parseColor(hex)

    fun paletteFor(themeId: String?): KronisWatchPalette {
        return when (themeId?.trim()?.lowercase()) {
            "plasma" -> KronisWatchPalette(
                "plasma", false, c("#08060f"), c("#0f0c1a"), c("#17132a"), c("#251e3d"),
                c("#332a52"), c("#e8e0ff"), c("#8a7aaa"), c("#c026d3"), c("#3b0f42"),
                c("#e879f9"), c("#4ade80"), c("#f87171"), c("#3b1010")
            )
            "moss" -> KronisWatchPalette(
                "moss", false, c("#060c08"), c("#0c1410"), c("#121e18"), c("#1c2c22"),
                c("#253830"), c("#d8ead2"), c("#6b8a70"), c("#22c55e"), c("#0f3320"),
                c("#86efac"), c("#22c55e"), c("#f87171"), c("#3b1010")
            )
            "dusk" -> KronisWatchPalette(
                "dusk", false, c("#0c0812"), c("#130f1c"), c("#1a1528"), c("#251e38"),
                c("#332a4c"), c("#ede0ff"), c("#8a78a8"), c("#f59e0b"), c("#3d2600"),
                c("#fcd34d"), c("#4ade80"), c("#f87171"), c("#3b1010")
            )
            "paper" -> KronisWatchPalette(
                "paper", true, c("#f5f0e8"), c("#fffcf5"), c("#f0ebe0"), c("#d8d0c0"),
                c("#bab0a0"), c("#1a1612"), c("#6b6058"), c("#c2410c"), c("#fde8d8"),
                c("#9a3412"), c("#15803d"), c("#b91c1c"), c("#fee2e2")
            )
            "copper" -> KronisWatchPalette(
                "copper", false, c("#0d0a06"), c("#140f08"), c("#1c1510"), c("#2a1e10"),
                c("#3a2a18"), c("#f0d8b0"), c("#8a7058"), c("#d97706"), c("#3d2200"),
                c("#fbbf24"), c("#65a30d"), c("#ef4444"), c("#3b1010")
            )
            "abyss" -> KronisWatchPalette(
                "abyss", false, c("#050a0e"), c("#0a1218"), c("#101b24"), c("#1a2a36"),
                c("#243848"), c("#dff2f8"), c("#6d92a3"), c("#06b6d4"), c("#083344"),
                c("#67e8f9"), c("#22c55e"), c("#f87171"), c("#3b1010")
            )
            "crimson" -> KronisWatchPalette(
                "crimson", false, c("#0e0608"), c("#170b0e"), c("#211015"), c("#331820"),
                c("#46212c"), c("#fce7ec"), c("#a0707c"), c("#e11d48"), c("#4c0519"),
                c("#fda4af"), c("#4ade80"), c("#fb7185"), c("#450a18")
            )
            "nordic" -> KronisWatchPalette(
                "nordic", false, c("#12161f"), c("#191f2c"), c("#222a3b"), c("#2c374c"),
                c("#394763"), c("#e5ebf5"), c("#8898b5"), c("#60a5fa"), c("#172a4f"),
                c("#bfdbfe"), c("#34d399"), c("#f87171"), c("#3f151b")
            )
            "olive" -> KronisWatchPalette(
                "olive", false, c("#090b06"), c("#11150c"), c("#191f12"), c("#262e1c"),
                c("#344027"), c("#e5ebd8"), c("#828e72"), c("#84cc16"), c("#263b06"),
                c("#bef264"), c("#4ade80"), c("#ef4444"), c("#3b1010")
            )
            "phosphor" -> KronisWatchPalette(
                "phosphor", false, c("#050805"), c("#0b110b"), c("#111a11"), c("#1a291a"),
                c("#253b25"), c("#d6f5e3"), c("#629678"), c("#10b981"), c("#064e3b"),
                c("#6ee7b7"), c("#34d399"), c("#f87171"), c("#3b1010")
            )
            "chalk" -> KronisWatchPalette(
                "chalk", true, c("#eef2f6"), c("#ffffff"), c("#e4e9f0"), c("#cfd8e3"),
                c("#b4c0d0"), c("#0f172a"), c("#475569"), c("#2563eb"), c("#dbeafe"),
                c("#1d4ed8"), c("#16a34a"), c("#dc2626"), c("#fee2e2")
            )
            else -> KronisWatchPalette(
                "void", false, c("#0a0a0c"), c("#111114"), c("#18181d"), c("#232329"),
                c("#2e2e38"), c("#e2e2ea"), c("#7a7a8c"), c("#6c63ff"), c("#2d2a5e"),
                c("#a49fff"), c("#22c55e"), c("#ef4444"), c("#3b1010")
            )
        }
    }

    fun roundedCard(
        fillColor: Int,
        strokeColor: Int,
        strokeWidthPx: Int,
        radiusPx: Float
    ): GradientDrawable {
        return GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = radiusPx
            setColor(fillColor)
            if (strokeWidthPx > 0) {
                setStroke(strokeWidthPx, strokeColor)
            }
        }
    }

    fun safeColor(hex: String?, fallback: Int): Int {
        if (hex.isNullOrBlank()) return fallback
        return try {
            Color.parseColor(hex.trim())
        } catch (_: Exception) {
            fallback
        }
    }

    /** Boosts overly dark category colors on AMOLED dark watch themes so icons stay crisp. */
    fun legibleIconColor(rawColor: Int, isLightTheme: Boolean): Int {
        if (isLightTheme) return rawColor
        val r = Color.red(rawColor) / 255f
        val g = Color.green(rawColor) / 255f
        val b = Color.blue(rawColor) / 255f
        val luminance = 0.2126f * r + 0.7152f * g + 0.0722f * b
        if (luminance >= 0.24f) return rawColor
        val hsv = FloatArray(3)
        Color.colorToHSV(rawColor, hsv)
        hsv[1] = minOf(hsv[1], 0.65f)
        hsv[2] = maxOf(hsv[2], 0.88f)
        return Color.HSVToColor(hsv)
    }

    fun applyLocalOptimisticSwitch(
        context: Context,
        canonical: String,
        label: String,
        colorHex: String,
        icon: String,
        iconPath: String,
        switchTsMs: Long = System.currentTimeMillis()
    ) {
        val appCtx = context.applicationContext
        val prefs = appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val current = read(appCtx)
        val updatedPicks = current.quickPicks.toMutableList()
        val existingIdx = updatedPicks.indexOfFirst {
            it.name.equals(canonical, ignoreCase = true) || it.label.equals(label, ignoreCase = true)
        }
        val pickedColor = if (existingIdx >= 0) updatedPicks[existingIdx].colorHex else colorHex
        val pickedIcon = if (existingIdx >= 0) updatedPicks[existingIdx].icon else icon
        val pickedIconPath = if (existingIdx >= 0) updatedPicks[existingIdx].iconPath else iconPath
        val resolvedTitle = label.ifEmpty { canonical }
        val resolvedIcon = WatchMaterialIcons.resolveName(pickedIcon, resolvedTitle)

        if (existingIdx >= 0) {
            val old = updatedPicks[existingIdx]
            updatedPicks[existingIdx] = old.copy(count = old.count + 1)
        }
        val picksArr = JSONArray()
        for (p in updatedPicks) {
            picksArr.put(JSONObject().apply {
                put("name", p.name)
                put("label", p.label)
                put("color_hex", p.colorHex)
                put("icon", p.icon)
                if (p.iconPath.isNotEmpty()) put("icon_path", p.iconPath)
                put("count", p.count)
            })
        }

        prefs.edit()
            .putString(KEY_ACTIVE_TITLE, resolvedTitle)
            .putString(KEY_ACTIVE_COLOR, pickedColor)
            .putString(KEY_ACTIVE_ICON, resolvedIcon)
            .apply {
                if (pickedIconPath.isNotEmpty()) putString(KEY_ACTIVE_ICON_PATH, pickedIconPath)
                else remove(KEY_ACTIVE_ICON_PATH)
            }
            .putLong(KEY_ACTIVE_START_MS, switchTsMs)
            .putLong(KEY_LOCAL_SWITCH_TS_MS, switchTsMs)
            .putInt(KEY_PENDING_SYNC_COUNT, current.pendingSyncCount + 1)
            .putString(KEY_QUICK_PICKS, picksArr.toString())
            .apply()

        WatchFaceState.applyOptimisticBlock(
            context = appCtx,
            title = resolvedTitle,
            colorHex = pickedColor,
            icon = resolvedIcon,
            iconPath = pickedIconPath,
            startMs = switchTsMs
        )
    }

    fun clearPendingSync(context: Context) {
        context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putInt(KEY_PENDING_SYNC_COUNT, 0)
            .putLong(KEY_LOCAL_SWITCH_TS_MS, 0L)
            .apply()
    }

    fun setPendingSyncCount(context: Context, count: Int) {
        val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val ed = prefs.edit().putInt(KEY_PENDING_SYNC_COUNT, count.coerceAtLeast(0))
        if (count <= 0) {
            ed.putLong(KEY_LOCAL_SWITCH_TS_MS, 0L)
        }
        ed.apply()
    }

    private fun cleanJsonStr(obj: JSONObject?, key: String): String {
        if (obj == null || obj.isNull(key)) return ""
        val raw = obj.optString(key, "").trim()
        return if (raw.equals("null", ignoreCase = true)) "" else raw
    }

    fun updateFromHubReply(context: Context, hubReply: JSONObject?) {
        if (hubReply == null) return
        val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val ed = prefs.edit()

        val mode = hubReply.optString("watch_menu_mode", "").trim().lowercase()
        if (mode == "grid" || mode == "wheel" || mode == "list") {
            ed.putString(KEY_MENU_MODE, mode)
        }

        val prevTheme = prefs.getString(KEY_THEME_ID, "void") ?: "void"
        val prevTitle = prefs.getString(KEY_ACTIVE_TITLE, "") ?: ""
        val prevIcon = prefs.getString(KEY_ACTIVE_ICON, "") ?: ""
        val prevIconPath = prefs.getString(KEY_ACTIVE_ICON_PATH, "") ?: ""
        val prevColor = prefs.getString(KEY_ACTIVE_COLOR, "") ?: ""
        val localSwitchTs = prefs.getLong(KEY_LOCAL_SWITCH_TS_MS, 0L)
        val hubStartMs = hubReply.optLong("active_start_ms", 0L)

        val theme = hubReply.optString("active_theme", "").trim().lowercase()
        if (theme.isNotEmpty()) {
            ed.putString(KEY_THEME_ID, theme)
        }

        // Preserve any newer offline local switch until Hub reply catches up to it.
        val hubIsFreshOrSynced = localSwitchTs == 0L || hubStartMs >= localSwitchTs
        val activeTitle = cleanJsonStr(hubReply, "active_title")
        val activeColor = cleanJsonStr(hubReply, "active_color")
        val activeIcon = cleanJsonStr(hubReply, "active_icon")
        val activeIconPath = cleanJsonStr(hubReply, "active_icon_path")

        if (hubIsFreshOrSynced) {
            if (activeTitle.isNotEmpty()) ed.putString(KEY_ACTIVE_TITLE, activeTitle)
            if (activeColor.isNotEmpty()) ed.putString(KEY_ACTIVE_COLOR, activeColor)
            if (activeIcon.isNotEmpty()) ed.putString(KEY_ACTIVE_ICON, activeIcon)
            if (activeIconPath.isNotEmpty()) {
                ed.putString(KEY_ACTIVE_ICON_PATH, activeIconPath)
            } else if (activeIcon.isNotEmpty()) {
                ed.remove(KEY_ACTIVE_ICON_PATH)
            }
            if (hubStartMs > 0L) ed.putLong(KEY_ACTIVE_START_MS, hubStartMs)
            ed.putInt(KEY_PENDING_SYNC_COUNT, 0)
            ed.putLong(KEY_LOCAL_SWITCH_TS_MS, 0L)
        }

        val picksArr = hubReply.optJSONArray("watch_quick_picks")
        if (picksArr != null && picksArr.length() > 0) {
            ed.putString(KEY_QUICK_PICKS, picksArr.toString())
        }
        ed.apply()

        WatchFaceState.syncUiFieldsFromHub(context, hubReply, allowBlockOverwrite = hubIsFreshOrSynced)

        val changed = (theme.isNotEmpty() && theme != prevTheme) ||
            (hubIsFreshOrSynced && (
                (activeIcon.isNotEmpty() && activeIcon != prevIcon) ||
                    activeIconPath != prevIconPath ||
                    (activeTitle.isNotEmpty() && activeTitle != prevTitle) ||
                    (activeColor.isNotEmpty() && activeColor != prevColor)
                ))
        if (changed) {
            WatchFaceState.requestAllComplicationUpdates(context.applicationContext)
        }
    }

    fun read(context: Context): WatchUiSnapshot {
        val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val menuMode = prefs.getString(KEY_MENU_MODE, "grid") ?: "grid"
        val themeId = prefs.getString(KEY_THEME_ID, "void") ?: "void"
        val activeTitle = prefs.getString(KEY_ACTIVE_TITLE, "Kronis Ready") ?: "Kronis Ready"
        val activeColor = prefs.getString(KEY_ACTIVE_COLOR, "#6c63ff") ?: "#6c63ff"
        val activeIcon = WatchMaterialIcons.resolveName(
            prefs.getString(KEY_ACTIVE_ICON, ""),
            activeTitle
        )
        val activeIconPath = prefs.getString(KEY_ACTIVE_ICON_PATH, "")?.trim().orEmpty()

        val picks = mutableListOf<WatchQuickPick>()
        val rawArr = prefs.getString(KEY_QUICK_PICKS, null)
        if (!rawArr.isNullOrBlank()) {
            try {
                val arr = JSONArray(rawArr)
                for (i in 0 until arr.length()) {
                    val obj = arr.optJSONObject(i) ?: continue
                    val name = cleanJsonStr(obj, "name")
                    if (name.isEmpty()) continue
                    val label = cleanJsonStr(obj, "label").ifEmpty { name }
                    val color = cleanJsonStr(obj, "color_hex").ifEmpty { "#6c63ff" }
                    val icon = WatchMaterialIcons.resolveName(cleanJsonStr(obj, "icon"), name)
                    val iconPath = cleanJsonStr(obj, "icon_path")
                    val count = obj.optInt("count", 0)
                    picks.add(WatchQuickPick(name, label, color, icon, iconPath, count))
                }
            } catch (_: Exception) {
            }
        }
        return WatchUiSnapshot(
            menuMode = menuMode,
            themeId = themeId,
            activeTitle = activeTitle,
            activeColorHex = activeColor,
            activeIcon = activeIcon,
            activeIconPath = activeIconPath,
            quickPicks = if (picks.isNotEmpty()) picks else defaultQuickPicks,
            activeStartMs = prefs.getLong(KEY_ACTIVE_START_MS, 0L),
            localSwitchTsMs = prefs.getLong(KEY_LOCAL_SWITCH_TS_MS, 0L),
            pendingSyncCount = prefs.getInt(KEY_PENDING_SYNC_COUNT, 0)
        )
    }
}
