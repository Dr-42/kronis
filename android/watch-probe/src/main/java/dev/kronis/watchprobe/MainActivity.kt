package dev.kronis.watchprobe

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import java.util.concurrent.Executors

class MainActivity : Activity() {

    private val ioExecutor = Executors.newSingleThreadExecutor()

    private lateinit var statusView: TextView
    private lateinit var feedbackView: TextView
    private lateinit var hostInput: EditText
    private lateinit var portInput: EditText

    private val quickLabels = listOf(
        Triple("clinical.rounds", "Rounds", false),
        Triple("clinical.opd", "OPD", false),
        Triple("clinical.microscopy", "Microscope", false),
        Triple("study.pathology", "Study", false),
        Triple("sleep", "Sleep", false),
        Triple("Wrong label", "Wrong label", true)
    )

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val config = HubConfig.load(this)

        val scroll = ScrollView(this).apply {
            setBackgroundColor(Color.parseColor("#0A0A0C"))
        }

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(44, 68, 44, 88)
            gravity = Gravity.CENTER_HORIZONTAL
            isFocusableInTouchMode = true
            descendantFocusability = ViewGroup.FOCUS_BEFORE_DESCENDANTS
        }

        val title = TextView(this).apply {
            text = "KRONIS WATCH"
            textSize = 15f
            setTextColor(Color.parseColor("#E2E2EA"))
        }
        root.addView(title)

        statusView = TextView(this).apply {
            textSize = 12f
            setPadding(0, 8, 0, 12)
        }
        root.addView(statusView)

        val startBtn = makeButton("Start Collector", "#6C63FF") {
            ensurePermissionsAndStart()
        }
        root.addView(startBtn)

        val stopBtn = makeButton("Stop Collector", "#2E2E38") {
            val stopIntent = Intent(this, CollectorService::class.java).apply {
                action = CollectorService.ACTION_STOP
            }
            startService(stopIntent)
            refreshStatus(false)
        }
        root.addView(stopBtn)

        val dumpBtn = makeButton("Dump & Reset Log", "#1F2937") {
            val dumpIntent = Intent(this, CollectorService::class.java).apply {
                action = CollectorService.ACTION_DUMP_NOW
            }
            startService(dumpIntent)
            feedbackView.text = "Dumping log to hub..."
            root.postDelayed({ refreshStatus(CollectorService.isRunning) }, 1_200L)
        }
        root.addView(dumpBtn)

        val probeBtn = makeButton("Sensor Probe (43)", "#18181D") {
            startActivity(Intent(this, ProbeActivity::class.java))
        }
        root.addView(probeBtn)

        val labelHeader = TextView(this).apply {
            text = "1-Tap MicroLabels"
            textSize = 12f
            setTextColor(Color.parseColor("#A49FFF"))
            setPadding(0, 18, 0, 6)
        }
        root.addView(labelHeader)

        feedbackView = TextView(this).apply {
            text = ""
            textSize = 11f
            setTextColor(Color.parseColor("#22C55E"))
            setPadding(0, 0, 0, 6)
        }
        root.addView(feedbackView)

        for ((canonical, caption, isNeg) in quickLabels) {
            val bg = if (isNeg) "#3B1010" else "#18181D"
            val btn = makeButton(caption, bg) {
                sendQuickLabel(canonical, caption, isNeg)
            }
            root.addView(btn)
        }

        val hubHeader = TextView(this).apply {
            text = "Telemetry Hub (:11210)"
            textSize = 12f
            setTextColor(Color.parseColor("#7A7A8C"))
            setPadding(0, 18, 0, 6)
        }
        root.addView(hubHeader)

        hostInput = EditText(this).apply {
            setText(config.host)
            hint = "Hub IP"
            setTextColor(Color.WHITE)
            setHintTextColor(Color.GRAY)
            textSize = 13f
        }
        root.addView(hostInput)

        portInput = EditText(this).apply {
            setText(config.port.toString())
            hint = "Port"
            setTextColor(Color.WHITE)
            setHintTextColor(Color.GRAY)
            textSize = 13f
        }
        root.addView(portInput)

        val saveBtn = makeButton("Save Hub", "#232329") {
            saveHubConfig()
        }
        root.addView(saveBtn)

        scroll.addView(root)
        setContentView(scroll)
        root.requestFocus()
        scroll.post { scroll.scrollTo(0, 0) }
        refreshStatus(CollectorService.isRunning)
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
            refreshStatus(false)
            return
        }
        if (extras.getBoolean("autostart", false)) {
            ensurePermissionsAndStart()
        }
    }

    override fun onResume() {
        super.onResume()
        refreshStatus(CollectorService.isRunning)
    }

    override fun onDestroy() {
        ioExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun makeButton(label: String, hexBg: String, onClick: () -> Unit): Button {
        val lp = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply {
            setMargins(0, 6, 0, 6)
        }
        return Button(this).apply {
            text = label
            textSize = 12f
            isAllCaps = false
            setTextColor(Color.WHITE)
            setBackgroundColor(Color.parseColor(hexBg))
            layoutParams = lp
            setOnClickListener { onClick() }
        }
    }

    private fun refreshStatus(running: Boolean) {
        val logKb = TelemetryLogBuffer(this).sizeBytes() / 1024L
        statusView.text = if (running) {
            "PASSIVE · log ${logKb}KB · :11210"
        } else {
            "IDLE · log ${logKb}KB"
        }
        statusView.setTextColor(
            if (running) Color.parseColor("#22C55E") else Color.parseColor("#7A7A8C")
        )
    }

    private fun saveHubConfig(): HubConfig {
        val current = HubConfig.load(this)
        val parsedPort = portInput.text.toString().trim().toIntOrNull() ?: HubConfig.DEFAULT_PORT
        val updated = current.copy(
            host = hostInput.text.toString().trim().ifEmpty { HubConfig.DEFAULT_HOST },
            port = parsedPort
        )
        HubConfig.save(this, updated)
        feedbackView.text = "Saved ${updated.host}:${updated.port}"
        return updated
    }

    private fun ensurePermissionsAndStart() {
        saveHubConfig()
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
        }
    }

    private fun startCollectorService() {
        val intent = Intent(this, CollectorService::class.java).apply {
            action = CollectorService.ACTION_START
        }
        startForegroundService(intent)
        refreshStatus(true)
    }

    private fun sendQuickLabel(canonical: String, caption: String, isNeg: Boolean) {
        val cfg = saveHubConfig()
        feedbackView.text = "Sending $caption..."
        ioExecutor.execute {
            val ok = HubSender.sendMicroLabel(cfg, canonical, "watch", isNeg)
            runOnUiThread {
                feedbackView.text = if (ok) "Sent: $caption" else "Send failed ($caption)"
            }
        }
    }
}
