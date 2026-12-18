package dev.kronis.watchprobe

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONObject
import java.util.concurrent.Executors
import kotlin.math.roundToInt

class MainActivity : Activity() {

    private val ioExecutor = Executors.newSingleThreadExecutor()

    private lateinit var scrollView: ScrollView
    private lateinit var rootLayout: LinearLayout
    private lateinit var brandView: TextView
    private lateinit var statusView: TextView
    private lateinit var heroCard: LinearLayout
    private lateinit var activeIconView: ImageView
    private lateinit var activeTitleView: TextView
    private lateinit var metaBadgeView: TextView
    private lateinit var menuHeaderView: TextView
    private lateinit var menuContainer: LinearLayout
    private lateinit var wrongLabelBtn: Button
    private lateinit var syncNowBtn: Button
    private lateinit var feedbackView: TextView
    private lateinit var drawerToggleBtn: Button
    private lateinit var drawerContainer: LinearLayout
    private lateinit var discoverySummaryView: TextView
    private lateinit var collectorStartBtn: Button
    private lateinit var collectorStopBtn: Button
    private lateinit var collectorDumpBtn: Button
    private lateinit var probeBtn: Button
    private lateinit var manualHubToggleBtn: Button
    private lateinit var manualHubBox: LinearLayout
    private lateinit var hubHeaderView: TextView
    private lateinit var hostInput: EditText
    private lateinit var portInput: EditText
    private lateinit var saveHubBtn: Button

    private var wheelIndex: Int = 0
    private var drawerExpanded: Boolean = false
    private var manualHubExpanded: Boolean = false
    private var uiSnapshot: WatchUiSnapshot = WatchUiSnapshot(
        menuMode = "grid",
        themeId = "void",
        activeTitle = "Kronis Ready",
        activeColorHex = "#6c63ff",
        activeIcon = "tag-outline",
        quickPicks = emptyList()
    )

    private fun dp(v: Float): Int = (v * resources.displayMetrics.density).roundToInt()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        HubSender.init(this)
        HubDiscovery.startNsdDiscovery(this)

        val config = HubConfig.load(this)
        uiSnapshot = WatchMenuCache.read(this)
        val dm = resources.displayMetrics
        val isRound = resources.configuration.isScreenRound
        val sidePad = if (isRound) (dm.widthPixels * 0.09f).roundToInt() else dp(12f)
        val topPad = if (isRound) (dm.heightPixels * 0.12f).roundToInt() else dp(14f)
        val bottomPad = if (isRound) (dm.heightPixels * 0.17f).roundToInt() else dp(24f)

        scrollView = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
        }

        rootLayout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(sidePad, topPad, sidePad, bottomPad)
            gravity = Gravity.CENTER_HORIZONTAL
            isFocusableInTouchMode = true
            descendantFocusability = ViewGroup.FOCUS_BEFORE_DESCENDANTS
        }

        // Top glanceable bar: brand + live transport/queue pill
        val topBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { setMargins(0, 0, 0, dp(6f)) }
        }
        brandView = TextView(this).apply {
            text = "◆ KRONIS"
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setTypeface(typeface, Typeface.BOLD)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        statusView = TextView(this).apply {
            textSize = 9.5f
            typeface = Typeface.MONOSPACE
            gravity = Gravity.END
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        topBar.addView(brandView)
        topBar.addView(statusView)
        rootLayout.addView(topBar)

        // Hero Card: Current block, elapsed duration, sync route
        heroCard = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(11f), dp(9f), dp(11f), dp(9f))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { setMargins(0, 0, 0, dp(8f)) }
        }
        val activeRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        activeIconView = ImageView(this).apply {
            scaleType = ImageView.ScaleType.FIT_CENTER
            layoutParams = LinearLayout.LayoutParams(dp(20f), dp(20f)).apply {
                setMargins(0, 0, dp(8f), 0)
            }
        }
        activeTitleView = TextView(this).apply {
            textSize = 14f
            typeface = Typeface.MONOSPACE
            setTypeface(typeface, Typeface.BOLD)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        activeRow.addView(activeIconView)
        activeRow.addView(activeTitleView)
        heroCard.addView(activeRow)

        metaBadgeView = TextView(this).apply {
            textSize = 9.5f
            typeface = Typeface.MONOSPACE
            setPadding(0, dp(3f), 0, 0)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        heroCard.addView(metaBadgeView)
        rootLayout.addView(heroCard)

        // Feedback line & Quick Switch section
        feedbackView = TextView(this).apply {
            text = ""
            textSize = 10f
            typeface = Typeface.MONOSPACE
            gravity = Gravity.CENTER
            visibility = View.GONE
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { setMargins(0, 0, 0, dp(5f)) }
        }
        rootLayout.addView(feedbackView)

        syncNowBtn = makeStyledButton("Sync Pending Switches Now") {
            syncPendingNow()
        }
        syncNowBtn.visibility = View.GONE
        rootLayout.addView(syncNowBtn)

        menuHeaderView = TextView(this).apply {
            textSize = 9.5f
            typeface = Typeface.MONOSPACE
            setTypeface(typeface, Typeface.BOLD)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { setMargins(0, dp(2f), 0, dp(5f)) }
        }
        rootLayout.addView(menuHeaderView)

        // Tactile 1-Tap Quick-Switch Container (grid | wheel | list)
        menuContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
        }
        rootLayout.addView(menuContainer)

        wrongLabelBtn = makeStyledButton("Not this (AI feedback)") {
            sendQuickSwitch("Wrong label", "Wrong label", true, "#ef4444", "close-circle", "")
        }
        rootLayout.addView(wrongLabelBtn)

        // Collapsible Diagnostics & Hub (zero manual IP typing needed in normal operation)
        drawerToggleBtn = makeStyledButton("Watch & Connection ▾") {
            drawerExpanded = !drawerExpanded
            drawerContainer.visibility = if (drawerExpanded) View.VISIBLE else View.GONE
            drawerToggleBtn.text = if (drawerExpanded) "Watch & Connection ▴" else "Watch & Connection ▾"
        }
        (drawerToggleBtn.layoutParams as? LinearLayout.LayoutParams)?.setMargins(0, dp(10f), 0, dp(4f))
        rootLayout.addView(drawerToggleBtn)

        drawerContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
        }

        discoverySummaryView = TextView(this).apply {
            textSize = 9.5f
            typeface = Typeface.MONOSPACE
            setPadding(dp(4f), dp(4f), dp(4f), dp(6f))
        }

        collectorDumpBtn = makeStyledButton("Flush & Sync Now") {
            syncPendingNow()
        }
        collectorStartBtn = makeStyledButton("Start Passive Collector") {
            ensurePermissionsAndStart(saveConfig = false)
        }
        collectorStopBtn = makeStyledButton("Pause Collector") {
            val stopIntent = Intent(this, CollectorService::class.java).apply {
                action = CollectorService.ACTION_STOP
            }
            startService(stopIntent)
            refreshCollectorStatus(false)
        }
        probeBtn = makeStyledButton("Sensor Probe (43)") {
            startActivity(Intent(this, ProbeActivity::class.java))
        }

        manualHubToggleBtn = makeStyledButton("Advanced Manual Hub IP ▾") {
            manualHubExpanded = !manualHubExpanded
            manualHubBox.visibility = if (manualHubExpanded) View.VISIBLE else View.GONE
            manualHubToggleBtn.text =
                if (manualHubExpanded) "Advanced Manual Hub IP ▴" else "Advanced Manual Hub IP ▾"
        }

        manualHubBox = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
        }

        hubHeaderView = TextView(this).apply {
            text = "FALLBACK LAN HOST (:11210)"
            textSize = 9.5f
            typeface = Typeface.MONOSPACE
            setPadding(0, dp(6f), 0, dp(4f))
        }
        hostInput = EditText(this).apply {
            setText(config.host)
            hint = "Auto-discovered (or LAN IP)"
            typeface = Typeface.MONOSPACE
            textSize = 11.5f
        }
        portInput = EditText(this).apply {
            setText(config.port.toString())
            hint = "Port"
            typeface = Typeface.MONOSPACE
            textSize = 11.5f
        }
        saveHubBtn = makeStyledButton("Save Fallback Host") {
            saveHubConfig()
        }

        manualHubBox.addView(hubHeaderView)
        manualHubBox.addView(hostInput)
        manualHubBox.addView(portInput)
        manualHubBox.addView(saveHubBtn)

        drawerContainer.addView(discoverySummaryView)
        drawerContainer.addView(collectorDumpBtn)
        drawerContainer.addView(collectorStartBtn)
        drawerContainer.addView(collectorStopBtn)
        drawerContainer.addView(probeBtn)
        drawerContainer.addView(manualHubToggleBtn)
        drawerContainer.addView(manualHubBox)
        rootLayout.addView(drawerContainer)

        scrollView.addView(rootLayout)
        setContentView(scrollView)
        rootLayout.requestFocus()
        scrollView.post { scrollView.scrollTo(0, 0) }

        requestBluetoothAndCorePermissionsOnFirstLaunch()
        renderAll(CollectorService.isRunning)
        handleLaunchIntent(intent)
        if (!CollectorService.isRunning &&
            checkSelfPermission(Manifest.permission.BODY_SENSORS) == PackageManager.PERMISSION_GRANTED &&
            checkSelfPermission(Manifest.permission.ACTIVITY_RECOGNITION) == PackageManager.PERMISSION_GRANTED &&
            intent?.extras?.getBoolean("stop", false) != true
        ) {
            startCollectorService()
        }
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleLaunchIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        HubDiscovery.startNsdDiscovery(this)
        syncFromCacheAndRefresh(CollectorService.isRunning)
        pingHubForLatestUi()
    }

    override fun onDestroy() {
        ioExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun handleLaunchIntent(launchIntent: Intent?) {
        val extras = launchIntent?.extras ?: return
        val extraHost = extras.getString("hub_host")?.trim()
        if (!extraHost.isNullOrEmpty()) {
            hostInput.setText(extraHost)
        }
        val extraPort = extras.getInt("hub_port", -1)
        if (extraPort > 0) {
            portInput.setText(extraPort.toString())
        }
        if (extras.getBoolean("stop", false)) {
            val stopIntent = Intent(this, CollectorService::class.java).apply {
                action = CollectorService.ACTION_STOP
            }
            startService(stopIntent)
            refreshCollectorStatus(false)
            return
        }
        if (extras.getBoolean("autostart", false)) {
            ensurePermissionsAndStart(saveConfig = !extraHost.isNullOrEmpty())
        }
    }

    private fun requestBluetoothAndCorePermissionsOnFirstLaunch() {
        val needed = mutableListOf(
            Manifest.permission.BODY_SENSORS,
            Manifest.permission.ACTIVITY_RECOGNITION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
            Manifest.permission.ACCESS_FINE_LOCATION
        )
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            needed.add(Manifest.permission.BLUETOOTH_CONNECT)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            needed.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        val missing = needed.filter {
            checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED
        }
        if (missing.isNotEmpty()) {
            requestPermissions(missing.toTypedArray(), 1002)
        }
    }

    private fun syncFromCacheAndRefresh(running: Boolean) {
        uiSnapshot = WatchMenuCache.read(this)
        if (uiSnapshot.quickPicks.isNotEmpty() && wheelIndex >= uiSnapshot.quickPicks.size) {
            wheelIndex = 0
        }
        renderAll(running)
    }

    private fun pingHubForLatestUi() {
        val cfg = HubConfig.load(this)
        ioExecutor.execute {
            val buf = TelemetryLogBuffer(this)
            var latestAck: HubSender.SendAck? = null

            // 1. Always drain interactive 1-tap priority switches FIRST (never behind 30k+ IMU rows).
            val prio = buf.readPriorityBatch(100)
            if (prio.events.isNotEmpty()) {
                val ack = HubSender.sendEventsWithAck(cfg, prio.events, this)
                if (ack.ok) {
                    buf.consumePriorityLines(prio.linesRead)
                    latestAck = ack
                }
            }
            WatchMenuCache.setPendingSyncCount(this, buf.priorityCount())

            // 2. Drain a slice of queued sensor logs if connected.
            val batch = buf.readHeadBatch(500)
            if (batch.events.isNotEmpty()) {
                val ack = HubSender.sendEventsWithAck(cfg, batch.events, this)
                if (ack.ok) {
                    buf.consumeHeadLines(batch.linesRead)
                    latestAck = ack
                }
            }

            if (latestAck == null || latestAck!!.alertJson == null) {
                val ping = JSONObject().apply {
                    put("ts_ms", System.currentTimeMillis())
                    put("kind", "watch_app_open")
                    put("value", 1.0)
                }
                val pingAck = HubSender.sendEventsWithAck(cfg, listOf(ping), this)
                if (pingAck.ok) {
                    latestAck = pingAck
                }
            }

            val ackFinal = latestAck
            if (ackFinal != null && ackFinal.ok && ackFinal.alertJson != null) {
                WatchMenuCache.updateFromHubReply(this, ackFinal.alertJson)
                WatchMenuCache.setPendingSyncCount(this, buf.priorityCount())
            }
            runOnUiThread {
                syncFromCacheAndRefresh(CollectorService.isRunning)
            }
        }
    }

    private fun syncPendingNow() {
        showFeedback("Syncing via Phone/LAN...", isOk = true)
        val dumpIntent = Intent(this, CollectorService::class.java).apply {
            action = CollectorService.ACTION_DUMP_NOW
        }
        if (CollectorService.isRunning) {
            startService(dumpIntent)
        }
        pingHubForLatestUi()
        rootLayout.postDelayed({
            syncFromCacheAndRefresh(CollectorService.isRunning)
            val snap = WatchMenuCache.read(this)
            if (snap.pendingSyncCount == 0) {
                showFeedback("Synced · ${HubDiscovery.lastRouteLabel(this)}", isOk = true)
            } else {
                showFeedback("Saved offline · waiting for Phone/Wi-Fi", isOk = true)
            }
        }, 1_100L)
    }

    private fun renderAll(running: Boolean) {
        val pal = WatchMenuCache.paletteFor(uiSnapshot.themeId)

        scrollView.setBackgroundColor(pal.bg)
        rootLayout.setBackgroundColor(pal.bg)
        brandView.setTextColor(pal.accentText)

        val activeBorderColor = WatchMenuCache.legibleIconColor(
            WatchMenuCache.safeColor(uiSnapshot.activeColorHex, pal.accent),
            pal.isLight
        )
        heroCard.background = WatchMenuCache.roundedCard(
            fillColor = pal.surface,
            strokeColor = activeBorderColor,
            strokeWidthPx = dp(1.5f),
            radiusPx = dp(12f).toFloat()
        )
        activeIconView.setImageBitmap(
            WatchMaterialIcons.renderBitmap(
                icon = uiSnapshot.activeIcon,
                fallbackNameOrTitle = uiSnapshot.activeTitle,
                sizePx = dp(20f),
                color = activeBorderColor,
                overridePath = uiSnapshot.activeIconPath
            )
        )
        activeTitleView.text = uiSnapshot.activeTitle
        activeTitleView.setTextColor(pal.text)

        val elapsedStr = formatElapsed(uiSnapshot.activeStartMs)
        val routeLabel = HubDiscovery.lastRouteLabel(this)
        metaBadgeView.text = when {
            uiSnapshot.pendingSyncCount > 0 ->
                "${elapsedStr}offline · ${uiSnapshot.pendingSyncCount} queued"
            routeLabel.isNotEmpty() ->
                "${elapsedStr}$routeLabel"
            else -> "${elapsedStr}tap below to switch"
        }
        metaBadgeView.setTextColor(if (uiSnapshot.pendingSyncCount > 0) pal.accentText else pal.text2)

        syncNowBtn.visibility = if (uiSnapshot.pendingSyncCount > 0) View.VISIBLE else View.GONE
        styleActionButton(syncNowBtn, pal.accentDim, pal.accent, pal.accentText)

        menuHeaderView.text = "QUICK SWITCH"
        menuHeaderView.setTextColor(pal.text2)

        refreshCollectorStatus(running)
        renderQuickMenu(pal)

        wrongLabelBtn.background = WatchMenuCache.roundedCard(
            fillColor = pal.redDim,
            strokeColor = pal.red,
            strokeWidthPx = dp(1f),
            radiusPx = dp(10f).toFloat()
        )
        wrongLabelBtn.setTextColor(pal.red)
        (wrongLabelBtn.layoutParams as? LinearLayout.LayoutParams)?.setMargins(0, dp(8f), 0, dp(2f))

        drawerToggleBtn.background = WatchMenuCache.roundedCard(
            fillColor = pal.surface,
            strokeColor = pal.border,
            strokeWidthPx = dp(1f),
            radiusPx = dp(10f).toFloat()
        )
        drawerToggleBtn.setTextColor(pal.text2)

        discoverySummaryView.text =
            "${HubDiscovery.describeAutoSummary(this, HubConfig.load(this))}\nLast route: $routeLabel"
        discoverySummaryView.setTextColor(pal.text2)

        styleActionButton(collectorDumpBtn, pal.accentDim, pal.accent, pal.accentText)
        styleActionButton(collectorStartBtn, pal.surface2, pal.border2, pal.text)
        styleActionButton(collectorStopBtn, pal.surface2, pal.border, pal.text2)
        styleActionButton(probeBtn, pal.surface2, pal.border, pal.text2)
        styleActionButton(manualHubToggleBtn, pal.surface, pal.border, pal.text2)
        styleActionButton(saveHubBtn, pal.surface2, pal.border2, pal.text)

        hubHeaderView.setTextColor(pal.text2)
        hostInput.setTextColor(pal.text)
        hostInput.setHintTextColor(pal.text2)
        portInput.setTextColor(pal.text)
        portInput.setHintTextColor(pal.text2)
    }

    private fun formatElapsed(startMs: Long): String {
        if (startMs <= 0L) return ""
        val diffMin = ((System.currentTimeMillis() - startMs) / 60_000L).coerceAtLeast(0L)
        return when {
            diffMin < 1L -> "just now · "
            diffMin < 60L -> "${diffMin}m · "
            else -> "${diffMin / 60L}h ${diffMin % 60L}m · "
        }
    }

    private fun styleActionButton(btn: Button, bg: Int, stroke: Int, fg: Int) {
        btn.background = WatchMenuCache.roundedCard(bg, stroke, dp(1f), dp(10f).toFloat())
        btn.setTextColor(fg)
    }

    private fun renderQuickMenu(pal: KronisWatchPalette) {
        menuContainer.removeAllViews()
        val picks = uiSnapshot.quickPicks
        if (picks.isEmpty()) return

        when (uiSnapshot.menuMode) {
            "wheel" -> renderWheelMenu(pal, picks)
            "list" -> renderListMenu(pal, picks)
            else -> renderGridMenu(pal, picks)
        }
    }

    private fun renderGridMenu(pal: KronisWatchPalette, picks: List<WatchQuickPick>) {
        val widthDp = resources.displayMetrics.widthPixels / resources.displayMetrics.density
        val cols = if (widthDp >= 180f) 2 else 1
        var idx = 0
        while (idx < picks.size) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT
                ).apply { setMargins(0, dp(3f), 0, dp(3f)) }
            }
            for (c in 0 until cols) {
                val item = picks.getOrNull(idx + c)
                if (item == null) {
                    val spacer = View(this).apply {
                        layoutParams = LinearLayout.LayoutParams(0, 1, 1f).apply {
                            if (c == 0 && cols == 2) setMargins(0, 0, dp(3f), 0)
                        }
                    }
                    row.addView(spacer)
                } else {
                    val tile = buildQuickTile(pal, item, compact = cols == 2)
                    tile.layoutParams = LinearLayout.LayoutParams(
                        0,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                        1f
                    ).apply {
                        if (cols == 2) {
                            if (c == 0) setMargins(0, 0, dp(3f), 0)
                            else setMargins(dp(3f), 0, 0, 0)
                        }
                    }
                    row.addView(tile)
                }
            }
            menuContainer.addView(row)
            idx += cols
        }
    }

    private fun renderWheelMenu(pal: KronisWatchPalette, picks: List<WatchQuickPick>) {
        val safeIdx = wheelIndex.coerceIn(0, picks.lastIndex)
        wheelIndex = safeIdx
        val current = picks[safeIdx]
        val isActive = current.label.equals(uiSnapshot.activeTitle, ignoreCase = true)
        val dotColor = WatchMenuCache.legibleIconColor(
            WatchMenuCache.safeColor(current.colorHex, pal.accent),
            pal.isLight
        )

        val focusCard = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(12f), dp(11f), dp(12f), dp(11f))
            background = WatchMenuCache.roundedCard(
                fillColor = if (isActive) pal.accentDim else pal.surface2,
                strokeColor = if (isActive) pal.accent else dotColor,
                strokeWidthPx = dp(if (isActive) 2f else 1f),
                radiusPx = dp(12f).toFloat()
            )
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { setMargins(0, dp(2f), 0, dp(6f)) }
        }

        val dotRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        val iconView = ImageView(this).apply {
            scaleType = ImageView.ScaleType.FIT_CENTER
            setImageBitmap(
                WatchMaterialIcons.renderBitmap(
                    icon = current.icon,
                    fallbackNameOrTitle = current.name,
                    sizePx = dp(22f),
                    color = dotColor,
                    overridePath = current.iconPath
                )
            )
            layoutParams = LinearLayout.LayoutParams(dp(22f), dp(22f)).apply {
                setMargins(0, 0, dp(7f), 0)
            }
        }
        val title = TextView(this).apply {
            text = current.label
            textSize = 14.5f
            typeface = Typeface.MONOSPACE
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(pal.text)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        dotRow.addView(iconView)
        dotRow.addView(title)
        focusCard.addView(dotRow)

        val sub = TextView(this).apply {
            val countStr = if (current.count > 0) "${current.count}× used" else "quick pick"
            text = "${safeIdx + 1}/${picks.size} · $countStr" + if (isActive) " · ACTIVE" else ""
            textSize = 10f
            typeface = Typeface.MONOSPACE
            setTextColor(pal.text2)
            setPadding(0, dp(4f), 0, 0)
        }
        focusCard.addView(sub)
        menuContainer.addView(focusCard)

        val navRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { setMargins(0, 0, 0, dp(5f)) }
        }
        val prevBtn = Button(this).apply {
            text = "‹ Prev"
            textSize = 11.5f
            typeface = Typeface.MONOSPACE
            isAllCaps = false
            setTextColor(pal.text)
            background = WatchMenuCache.roundedCard(pal.surface2, pal.border2, dp(1f), dp(10f).toFloat())
            minHeight = dp(40f)
            setPadding(dp(8f), dp(4f), dp(8f), dp(4f))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                setMargins(0, 0, dp(3f), 0)
            }
            setOnClickListener {
                wheelIndex = (wheelIndex - 1 + picks.size) % picks.size
                renderQuickMenu(pal)
            }
        }
        val nextBtn = Button(this).apply {
            text = "Next ›"
            textSize = 11.5f
            typeface = Typeface.MONOSPACE
            isAllCaps = false
            setTextColor(pal.text)
            background = WatchMenuCache.roundedCard(pal.surface2, pal.border2, dp(1f), dp(10f).toFloat())
            minHeight = dp(40f)
            setPadding(dp(8f), dp(4f), dp(8f), dp(4f))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                setMargins(dp(3f), 0, 0, 0)
            }
            setOnClickListener {
                wheelIndex = (wheelIndex + 1) % picks.size
                renderQuickMenu(pal)
            }
        }
        navRow.addView(prevBtn)
        navRow.addView(nextBtn)
        menuContainer.addView(navRow)

        val switchBtn = Button(this).apply {
            text = if (isActive) "Active: ${current.label}" else "Switch to ${current.label}"
            textSize = 12.5f
            typeface = Typeface.MONOSPACE
            setTypeface(typeface, Typeface.BOLD)
            isAllCaps = false
            setTextColor(if (pal.isLight) Color.WHITE else pal.text)
            background = WatchMenuCache.roundedCard(pal.accent, pal.accent, dp(1f), dp(10f).toFloat())
            minHeight = dp(44f)
            setPadding(dp(10f), dp(6f), dp(10f), dp(6f))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { setMargins(0, dp(2f), 0, dp(2f)) }
            setOnClickListener {
                sendQuickSwitch(
                    current.name,
                    current.label,
                    false,
                    current.colorHex,
                    current.icon,
                    current.iconPath
                )
            }
        }
        menuContainer.addView(switchBtn)
    }

    private fun renderListMenu(pal: KronisWatchPalette, picks: List<WatchQuickPick>) {
        for (item in picks) {
            val row = buildQuickTile(pal, item, compact = false)
            row.layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { setMargins(0, dp(3f), 0, dp(3f)) }
            menuContainer.addView(row)
        }
    }

    private fun buildQuickTile(
        pal: KronisWatchPalette,
        item: WatchQuickPick,
        compact: Boolean
    ): LinearLayout {
        val isActive = item.label.equals(uiSnapshot.activeTitle, ignoreCase = true) ||
            item.name.equals(uiSnapshot.activeTitle, ignoreCase = true)
        val dotColor = WatchMenuCache.legibleIconColor(
            WatchMenuCache.safeColor(item.colorHex, pal.accent),
            pal.isLight
        )

        return LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            isClickable = true
            isFocusable = true
            minimumHeight = dp(44f)
            setPadding(
                dp(if (compact) 8f else 11f),
                dp(if (compact) 10f else 11f),
                dp(if (compact) 8f else 11f),
                dp(if (compact) 10f else 11f)
            )
            background = WatchMenuCache.roundedCard(
                fillColor = if (isActive) pal.accentDim else pal.surface2,
                strokeColor = if (isActive) dotColor else pal.border,
                strokeWidthPx = dp(if (isActive) 2f else 1f),
                radiusPx = dp(10f).toFloat()
            )
            setOnClickListener {
                sendQuickSwitch(item.name, item.label, false, item.colorHex, item.icon, item.iconPath)
            }

            val iconSz = dp(if (compact) 16f else 18f)
            val iconView = ImageView(this@MainActivity).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                setImageBitmap(
                    WatchMaterialIcons.renderBitmap(
                        icon = item.icon,
                        fallbackNameOrTitle = item.name,
                        sizePx = iconSz,
                        color = dotColor,
                        overridePath = item.iconPath
                    )
                )
                layoutParams = LinearLayout.LayoutParams(iconSz, iconSz).apply {
                    setMargins(0, 0, dp(7f), 0)
                }
            }
            addView(iconView)

            val label = TextView(this@MainActivity).apply {
                text = item.label
                textSize = if (compact) 11.5f else 12.5f
                typeface = Typeface.MONOSPACE
                if (isActive) setTypeface(typeface, Typeface.BOLD)
                setTextColor(if (isActive) pal.text else pal.text)
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(label)

            if (!compact && item.count > 0) {
                val cnt = TextView(this@MainActivity).apply {
                    text = "${item.count}×"
                    textSize = 9.5f
                    typeface = Typeface.MONOSPACE
                    setTextColor(pal.text2)
                    setPadding(dp(4f), 0, 0, 0)
                }
                addView(cnt)
            }
        }
    }

    private fun makeStyledButton(label: String, onClick: () -> Unit): Button {
        val lp = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply {
            setMargins(0, dp(3f), 0, dp(3f))
        }
        return Button(this).apply {
            text = label
            textSize = 11.5f
            typeface = Typeface.MONOSPACE
            isAllCaps = false
            minHeight = dp(40f)
            setPadding(dp(10f), dp(6f), dp(10f), dp(6f))
            layoutParams = lp
            setOnClickListener { onClick() }
        }
    }

    private fun refreshCollectorStatus(running: Boolean) {
        val pal = WatchMenuCache.paletteFor(uiSnapshot.themeId)
        val pending = uiSnapshot.pendingSyncCount
        val logKb = TelemetryLogBuffer(this).sizeBytes() / 1024L
        statusView.text = when {
            pending > 0 -> "○ ${pending}q · ${logKb}K"
            running -> "● ${logKb}K"
            else -> "○ paused"
        }
        statusView.setTextColor(if (running && pending == 0) pal.green else pal.accentText)
    }

    private fun showFeedback(msg: String, isOk: Boolean) {
        val pal = WatchMenuCache.paletteFor(uiSnapshot.themeId)
        feedbackView.visibility = View.VISIBLE
        feedbackView.text = msg
        feedbackView.setTextColor(if (isOk) pal.green else pal.accentText)
    }

    private fun saveHubConfig(): HubConfig {
        val current = HubConfig.load(this)
        val parsedPort = portInput.text.toString().trim().toIntOrNull() ?: HubConfig.DEFAULT_PORT
        val updated = current.copy(
            host = hostInput.text.toString().trim().ifEmpty { HubConfig.DEFAULT_HOST },
            port = parsedPort
        )
        HubConfig.save(this, updated)
        showFeedback("Fallback host saved: ${updated.host}:${updated.port}", isOk = true)
        return updated
    }

    private fun ensurePermissionsAndStart(saveConfig: Boolean = false) {
        if (saveConfig) {
            saveHubConfig()
        }
        val needed = mutableListOf(
            Manifest.permission.BODY_SENSORS,
            Manifest.permission.ACTIVITY_RECOGNITION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
            Manifest.permission.ACCESS_FINE_LOCATION
        )
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            needed.add(Manifest.permission.BLUETOOTH_CONNECT)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            needed.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        val missing = needed.filter {
            checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED
        }
        if (missing.isNotEmpty()) {
            requestPermissions(missing.toTypedArray(), 1001)
        } else {
            startCollectorService()
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == 1001) {
            startCollectorService()
        } else if (requestCode == 1002) {
            syncFromCacheAndRefresh(CollectorService.isRunning)
        }
    }

    private fun startCollectorService() {
        val intent = Intent(this, CollectorService::class.java).apply {
            action = CollectorService.ACTION_START
        }
        startForegroundService(intent)
        refreshCollectorStatus(true)
    }

    private fun sendQuickSwitch(
        canonical: String,
        caption: String,
        isNeg: Boolean,
        colorHex: String,
        icon: String,
        iconPath: String
    ) {
        val now = System.currentTimeMillis()
        // 1. Offline-first optimistic local state + watchface update BEFORE any transport attempt.
        if (!isNeg) {
            WatchMenuCache.applyLocalOptimisticSwitch(
                context = this,
                canonical = canonical,
                label = caption,
                colorHex = colorHex,
                icon = icon,
                iconPath = iconPath,
                switchTsMs = now
            )
            syncFromCacheAndRefresh(CollectorService.isRunning)
            showFeedback("Active: $caption · syncing...", isOk = true)
        } else {
            showFeedback("Flagging Wrong label...", isOk = true)
        }

        // 2. Append to priority queue BEFORE attempting transport so even app-kill doesn't drop it,
        //    and send ONLY pending priority switches immediately (bypassing any 30k+ IMU backlog!).
        val ev = JSONObject().apply {
            put("ts_ms", now)
            put("kind", "micro_label")
            put("label", canonical)
            put("context", "watch")
            put("is_negative", isNeg)
        }
        val buf = TelemetryLogBuffer(this)
        buf.appendPriorityEvent(ev)
        WatchMenuCache.setPendingSyncCount(this, buf.priorityCount())

        // 3. Flush ONLY the priority switch queue immediately over BT companion <-> Phone or Wi-Fi/NSD.
        val cfg = HubConfig.load(this)
        ioExecutor.execute {
            val prio = buf.readPriorityBatch(100)
            val toSend = if (prio.events.isNotEmpty()) prio.events else listOf(ev)
            val ack = HubSender.sendEventsWithAck(cfg, toSend, this)
            if (ack.ok) {
                if (prio.linesRead > 0) {
                    buf.consumePriorityLines(prio.linesRead)
                }
                WatchMenuCache.setPendingSyncCount(this, buf.priorityCount())
                if (ack.alertJson != null) {
                    WatchMenuCache.updateFromHubReply(this, ack.alertJson)
                }
            }
            runOnUiThread {
                if (ack.ok) {
                    val route = if (ack.routeLabel.isNotEmpty()) " (${ack.routeLabel})" else ""
                    showFeedback(
                        if (isNeg) "Feedback synced$route" else "Active: $caption$route",
                        isOk = true
                    )
                } else {
                    showFeedback("Saved locally · queued for Phone/Wi-Fi", isOk = true)
                }
                syncFromCacheAndRefresh(CollectorService.isRunning)
            }
        }
    }
}
