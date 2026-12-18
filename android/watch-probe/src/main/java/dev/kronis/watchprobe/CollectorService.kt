package dev.kronis.watchprobe

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.TriggerEvent
import android.hardware.TriggerEventListener
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.util.ArrayDeque

class CollectorService : Service(), SensorEventListener {

    companion object {
        private const val TAG = "KRONIS_COLLECTOR"
        private const val CHANNEL_ID = "kronis_collector_health"
        private const val ALERT_CHANNEL_ID = "kronis_block_alerts"
        private const val NOTIFICATION_ID = 4201
        private const val ALERT_NOTIFICATION_ID = 4202
        private const val DUMP_INTERVAL_ACTIVE_MS = 300_000L // 5 min open -> stream -> reset
        private const val DUMP_INTERVAL_IDLE_MS = 900_000L // 15 min when off-body/charging
        private const val DUMP_BACKOFF_MS = 300_000L
        private const val HR_SAMPLE_WINDOW_MS = 15_000L
        private const val HR_CYCLE_INTERVAL_MS = 900_000L // 15 min on-body passive-friendly HR probe
        private const val HR_WAKE_COOLDOWN_MS = 300_000L // max 1 quick HR lock / 5 min on wake
        private const val SCREEN_COMPLICATION_COOLDOWN_MS = 30_000L
        private const val IMU_BURST_WINDOW_MS = 10_000L // 10s passive accel+gyro capture burst
        private const val IMU_MOTION_COOLDOWN_MS = 180_000L // max 1 burst / 3 min on motion
        private const val IMU_PERIODIC_INTERVAL_MS = 600_000L // 10 min stationary baseline check
        private const val SENSOR_FIFO_IMU_US = 15_000_000 // 15s FIFO buffers entire 10s burst
        private const val SENSOR_FIFO_LOW_US = 120_000_000 // 2m FIFO for passive step counter
        private const val STAGING_FLUSH_THRESHOLD = 128
        private const val PRIORITY_GRACE_MS = 8_000L
        private const val MAX_BATCH_SIZE = 500
        private const val MAX_BATCHES_PER_FLUSH = 16

        private const val TYPE_SIGNIFICANT_MOTION = 17

        const val ACTION_START = "dev.kronis.watchprobe.action.START"
        const val ACTION_STOP = "dev.kronis.watchprobe.action.STOP"
        const val ACTION_DUMP_NOW = "dev.kronis.watchprobe.action.DUMP_NOW"
        const val ACTION_ALERT_DECISION = "dev.kronis.watchprobe.action.ALERT_DECISION"
        const val EXTRA_INFERENCE_ID = "inference_id"
        const val EXTRA_LABEL = "label"
        const val EXTRA_ACCEPT = "accept"

        @Volatile
        var isRunning: Boolean = false
            private set
    }

    private lateinit var sensorManager: SensorManager
    private lateinit var logBuffer: TelemetryLogBuffer
    private var sensorThread: HandlerThread? = null
    private var sensorHandler: Handler? = null
    private var flushThread: HandlerThread? = null
    private var flushHandler: Handler? = null
    private var wakeLock: PowerManager.WakeLock? = null

    private var sigMotionSensor: Sensor? = null
    private var sigMotionListener: TriggerEventListener? = null
    private var activeSensorsCount = 0
    @Volatile
    private var isOffBody: Boolean = false
    @Volatile
    private var isCharging: Boolean = false
    @Volatile
    private var imuBurstActive: Boolean = false
    @Volatile
    private var lastImuBurstMs: Long = 0L
    @Volatile
    private var hrActive: Boolean = false
    @Volatile
    private var gpsActive: Boolean = false
    @Volatile
    private var workoutActiveSinceMs: Long = 0L
    private var locationManager: LocationManager? = null
    private var lastBatterySentPct: Int = -1
    private var lastBatterySentPlugged: Int = -1
    @Volatile
    private var lastHrBpm: Double = 0.0
    @Volatile
    private var lastHrSampleMs: Long = 0L
    @Volatile
    private var lastHrAttemptMs: Long = 0L
    @Volatile
    private var lastScreenRefreshMs: Long = 0L
    @Volatile
    private var hrBurstValidCount: Int = 0
    @Volatile
    private var lastHubSuccessMs: Long = 0L
    @Volatile
    private var lastStepCounterVal: Float = -1f
    @Volatile
    private var pendingStepsDelta: Long = 0L
    @Volatile
    private var unpushedStepsDelta: Long = 0L
    @Volatile
    private var latestHubReply: JSONObject? = null

    private val watchLocationListener = LocationListener { loc: Location ->
        val ev = JSONObject().apply {
            put("ts_ms", loc.time)
            put("kind", "gps")
            put("lat", loc.latitude)
            put("lon", loc.longitude)
            put("provider", "watch")
            if (loc.hasAltitude()) put("ele", loc.altitude)
            if (loc.hasSpeed()) put("speed", loc.speed.toDouble())
        }
        enqueueEvent(ev)
    }

    private val queueLock = Any()
    private val stagingQueue = ArrayDeque<JSONObject>(256)
    private var trackedAlertId: String? = null
    private var trackedAlertFirstSeenMs: Long = 0L
    private var notifiedAlertId: String? = null

    private val screenReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            val action = intent?.action ?: return
            val state = when (action) {
                Intent.ACTION_SCREEN_ON -> "on"
                Intent.ACTION_SCREEN_OFF -> "off"
                Intent.ACTION_USER_PRESENT -> "unlocked"
                else -> action
            }
            val ev = JSONObject().apply {
                put("ts_ms", System.currentTimeMillis())
                put("kind", "screen")
                put("state", state)
            }
            enqueueEvent(ev)
            if (action == Intent.ACTION_SCREEN_ON || action == Intent.ACTION_USER_PRESENT) {
                val now = System.currentTimeMillis()
                if (!isOffBody && !isCharging && !hrActive && (now - lastHrAttemptMs >= HR_WAKE_COOLDOWN_MS)) {
                    flushHandler?.post { startHeartRateBurst() }
                }
                if (now - lastScreenRefreshMs >= SCREEN_COMPLICATION_COOLDOWN_MS) {
                    lastScreenRefreshMs = now
                    WatchFaceState.requestAllComplicationUpdates(this@CollectorService)
                }
            }
        }
    }

    private val batteryReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action != Intent.ACTION_BATTERY_CHANGED) return
            val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
            val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
            val plugged = intent.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0)
            val status = intent.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
            val pct = if (scale > 0 && level >= 0) (level * 100.0) / scale else -1.0
            val pctInt = pct.toInt()
            val chargingNow = plugged != 0 || status == BatteryManager.BATTERY_STATUS_CHARGING

            if (chargingNow != isCharging) {
                isCharging = chargingNow
                updateHighPowerSensorState()
            }

            // Dedup redundant battery intents if percentage and plugged state haven't changed
            if (pctInt == lastBatterySentPct && plugged == lastBatterySentPlugged) return
            lastBatterySentPct = pctInt
            lastBatterySentPlugged = plugged
            if (pctInt >= 0) {
                WatchFaceState.updateFromCollector(
                    context = this@CollectorService,
                    hrBpm = lastHrBpm.takeIf { it > 0.0 },
                    batteryPct = pctInt,
                    localStepsDelta = 0L,
                    gpsMode = currentGpsMode(),
                    syncOk = latestHubReply != null,
                    hubReply = null,
                    broadcastComplications = false
                )
            }

            val ev = JSONObject().apply {
                put("ts_ms", System.currentTimeMillis())
                put("kind", "battery")
                put("pct", pct)
                put("plugged", plugged)
                put("status", status)
            }
            enqueueEvent(ev)
        }
    }

    private val imuPeriodicRunnable = object : Runnable {
        override fun run() {
            if (isRunning && !isOffBody && !isCharging) {
                val now = System.currentTimeMillis()
                if (!imuBurstActive && now - lastImuBurstMs >= IMU_MOTION_COOLDOWN_MS) {
                    startImuBurst("periodic")
                }
            }
            flushHandler?.postDelayed(this, IMU_PERIODIC_INTERVAL_MS)
        }
    }

    private val imuStopRunnable = Runnable {
        stopImuBurst()
    }

    private val hrStartRunnable = object : Runnable {
        override fun run() {
            if (!isRunning || isOffBody || isCharging) {
                stopHeartRateBurst()
            } else {
                startHeartRateBurst()
            }
            flushHandler?.postDelayed(this, HR_CYCLE_INTERVAL_MS)
        }
    }

    private val hrStopRunnable = Runnable {
        stopHeartRateBurst()
    }

    private val dumpRunnable = object : Runnable {
        override fun run() {
            val ok = dumpAndResetLog()
            val nextDelay = when {
                !ok -> DUMP_BACKOFF_MS
                isOffBody || isCharging -> DUMP_INTERVAL_IDLE_MS
                else -> DUMP_INTERVAL_ACTIVE_MS
            }
            flushHandler?.postDelayed(this, nextDelay)
        }
    }

    override fun onCreate() {
        super.onCreate()
        HubSender.init(this)
        HubDiscovery.startNsdDiscovery(this)
        sensorManager = getSystemService(Context.SENSOR_SERVICE) as SensorManager
        logBuffer = TelemetryLogBuffer(this)
        locationManager = getSystemService(Context.LOCATION_SERVICE) as? LocationManager
        createNotificationChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopCollector()
            stopSelf()
            return START_NOT_STICKY
        }

        if (intent?.action == ACTION_DUMP_NOW) {
            flushHandler?.post { dumpAndResetLog() }
            return START_STICKY
        }

        if (intent?.action == ACTION_ALERT_DECISION) {
            val infId = intent.getStringExtra(EXTRA_INFERENCE_ID)
            val label = intent.getStringExtra(EXTRA_LABEL) ?: ""
            val accept = intent.getBooleanExtra(EXTRA_ACCEPT, false)
            val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            manager.cancel(ALERT_NOTIFICATION_ID)
            if (!infId.isNullOrEmpty() && label.isNotEmpty()) {
                val ev = JSONObject().apply {
                    put("ts_ms", System.currentTimeMillis())
                    put("kind", "micro_label")
                    put("label", label)
                    put("context", "inference_review")
                    put("target_node_id", infId)
                    put("is_negative", !accept)
                }
                logBuffer.appendPriorityEvent(ev)
                flushHandler?.post { dumpAndResetLog() }
            }
            return START_STICKY
        }

        if (!isRunning) {
            startCollector()
        }
        return START_STICKY
    }

    override fun onDestroy() {
        stopCollector()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun startCollector() {
        isRunning = true
        val notification = buildNotification("Passive log + 5m sync to :11210")
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val hasLoc = checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
                checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
            val fgTypes = if (hasLoc && Build.VERSION.SDK_INT >= 34) {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_HEALTH or ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION
            } else {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_HEALTH
            }
            startForeground(
                NOTIFICATION_ID,
                notification,
                fgTypes
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }

        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        // Do NOT hold wakeLock continuously; acquire briefly only during periodic log dumps.
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "kronis:collector").apply {
            setReferenceCounted(false)
        }

        val bm = getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
        isCharging = bm?.isCharging == true

        sensorThread = HandlerThread("kronis-sensors").also { it.start() }
        sensorHandler = Handler(sensorThread!!.looper)

        flushThread = HandlerThread("kronis-flush").also { it.start() }
        flushHandler = Handler(flushThread!!.looper)

        registerPassiveSensors()
        updateHighPowerSensorState()
        registerSystemReceivers()

        flushHandler?.postDelayed(dumpRunnable, 3_000L)
        flushHandler?.postDelayed(hrStartRunnable, 2_000L)
        flushHandler?.postDelayed(imuPeriodicRunnable, IMU_PERIODIC_INTERVAL_MS)
        Log.i(TAG, "Passive collector started (passiveTriggers=$activeSensorsCount, charging=$isCharging)")
    }

    private fun stopCollector() {
        if (!isRunning) return
        isRunning = false

        flushHandler?.removeCallbacks(dumpRunnable)
        flushHandler?.removeCallbacks(hrStartRunnable)
        flushHandler?.removeCallbacks(hrStopRunnable)
        flushHandler?.removeCallbacks(imuPeriodicRunnable)
        flushHandler?.removeCallbacks(imuStopRunnable)
        stopWatchGpsFallback()
        stopImuBurst()
        stopHeartRateBurst()
        dumpAndResetLog()

        try {
            sensorManager.unregisterListener(this)
        } catch (e: Exception) {
            Log.w(TAG, "unregisterListener error: ${e.message}")
        }

        sigMotionSensor?.let { sensor ->
            sigMotionListener?.let { listener ->
                try {
                    sensorManager.cancelTriggerSensor(listener, sensor)
                } catch (_: Exception) {
                }
            }
        }

        try {
            unregisterReceiver(screenReceiver)
        } catch (_: Exception) {
        }
        try {
            unregisterReceiver(batteryReceiver)
        } catch (_: Exception) {
        }

        sensorThread?.quitSafely()
        sensorThread = null
        sensorHandler = null

        flushThread?.quitSafely()
        flushThread = null
        flushHandler = null

        try {
            if (wakeLock?.isHeld == true) {
                wakeLock?.release()
            }
        } catch (_: Exception) {
        }
        wakeLock = null

        stopForeground(STOP_FOREGROUND_REMOVE)
        Log.i(TAG, "Collector stopped")
    }

    private fun registerPassiveSensors() {
        val handler = sensorHandler ?: return
        activeSensorsCount = 0

        registerSensor(Sensor.TYPE_STEP_COUNTER, SensorManager.SENSOR_DELAY_NORMAL, SENSOR_FIFO_LOW_US)
        registerSensor(Sensor.TYPE_LOW_LATENCY_OFFBODY_DETECT, SensorManager.SENSOR_DELAY_NORMAL, 0)

        sigMotionSensor = sensorManager.getDefaultSensor(TYPE_SIGNIFICANT_MOTION)
        sigMotionSensor?.let { sensor ->
            val listener = object : TriggerEventListener() {
                override fun onTrigger(event: TriggerEvent?) {
                    if (event != null) {
                        val vals = JSONArray()
                        for (v in event.values) {
                            vals.put(v.toDouble())
                        }
                        val ev = JSONObject().apply {
                            put("ts_ms", toWallClockMs(event.timestamp))
                            put("kind", "significant_motion")
                            put("values", vals)
                        }
                        enqueueEvent(ev)
                    }
                    val now = System.currentTimeMillis()
                    if (isRunning && !isOffBody && !isCharging &&
                        !imuBurstActive && (now - lastImuBurstMs >= IMU_MOTION_COOLDOWN_MS)
                    ) {
                        sensorHandler?.post { startImuBurst("significant_motion") }
                    }
                    if (isRunning) {
                        sensorManager.requestTriggerSensor(this, sensor)
                    }
                }
            }
            sigMotionListener = listener
            if (sensorManager.requestTriggerSensor(listener, sensor)) {
                activeSensorsCount += 1
            }
        }

        Log.d(TAG, "Registered passive sensors on ${handler.looper.thread.name}")
    }

    private fun updateHighPowerSensorState() {
        val shouldRun = isRunning && !isOffBody && !isCharging
        if (shouldRun) {
            val now = System.currentTimeMillis()
            if (!imuBurstActive && now - lastImuBurstMs >= IMU_MOTION_COOLDOWN_MS) {
                startImuBurst("state_active")
            }
            if (!hrActive && now > 0L) {
                startHeartRateBurst()
            }
        } else {
            stopImuBurst()
            stopHeartRateBurst()
            flushStagingToDiskLog()
            Log.i(TAG, "Off-body/charging detected; paused burst IMU & HR probes")
        }
    }

    private fun startImuBurst(reason: String) {
        if (!isRunning || isOffBody || isCharging || imuBurstActive) return
        val handler = sensorHandler ?: return
        imuBurstActive = true
        lastImuBurstMs = System.currentTimeMillis()
        // Sample 12.5 Hz Accel + Gyro strictly in short 10s hardware-batched bursts
        registerSensor(Sensor.TYPE_ACCELEROMETER, 80_000, SENSOR_FIFO_IMU_US)
        registerSensor(Sensor.TYPE_GYROSCOPE, 80_000, SENSOR_FIFO_IMU_US)
        flushHandler?.removeCallbacks(imuStopRunnable)
        flushHandler?.postDelayed(imuStopRunnable, IMU_BURST_WINDOW_MS)
        Log.i(TAG, "Started 10s batched IMU burst ($reason) on ${handler.looper.thread.name}")
    }

    private fun stopImuBurst() {
        flushHandler?.removeCallbacks(imuStopRunnable)
        if (!imuBurstActive) return
        imuBurstActive = false
        unregisterSensorType(Sensor.TYPE_ACCELEROMETER)
        unregisterSensorType(Sensor.TYPE_GYROSCOPE)
        flushStagingToDiskLog()
        Log.d(TAG, "Stopped IMU burst; events appended to local log (${logBuffer.sizeBytes()} B)")
    }

    private fun startHeartRateBurst() {
        if (!isRunning || isOffBody || isCharging || hrActive) return
        val handler = sensorHandler ?: return
        val hrSensor = sensorManager.getDefaultSensor(Sensor.TYPE_HEART_RATE) ?: return
        hrBurstValidCount = 0
        lastHrAttemptMs = System.currentTimeMillis()
        if (sensorManager.registerListener(this, hrSensor, SensorManager.SENSOR_DELAY_NORMAL, 0, handler)) {
            hrActive = true
            flushHandler?.removeCallbacks(hrStopRunnable)
            flushHandler?.postDelayed(hrStopRunnable, HR_SAMPLE_WINDOW_MS)
        }
    }

    private fun stopHeartRateBurst() {
        flushHandler?.removeCallbacks(hrStopRunnable)
        if (!hrActive) return
        hrActive = false
        unregisterSensorType(Sensor.TYPE_HEART_RATE)
    }

    private fun unregisterSensorType(sensorType: Int) {
        val sensor = sensorManager.getDefaultSensor(sensorType) ?: return
        try {
            sensorManager.unregisterListener(this, sensor)
        } catch (_: Exception) {
        }
    }

    private fun registerSensor(sensorType: Int, samplingPeriodUs: Int, maxReportLatencyUs: Int) {
        val handler = sensorHandler ?: return
        val sensor = sensorManager.getDefaultSensor(sensorType)
        if (sensor == null) {
            Log.w(TAG, "Sensor type $sensorType not available on device")
            return
        }
        val ok = sensorManager.registerListener(this, sensor, samplingPeriodUs, maxReportLatencyUs, handler)
        if (ok) {
            activeSensorsCount += 1
        } else {
            Log.w(TAG, "Failed registering sensor type $sensorType (${sensor.name})")
        }
    }

    private fun registerSystemReceivers() {
        val screenFilter = IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_ON)
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_USER_PRESENT)
        }
        val batteryFilter = IntentFilter(Intent.ACTION_BATTERY_CHANGED)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(screenReceiver, screenFilter, Context.RECEIVER_NOT_EXPORTED)
            registerReceiver(batteryReceiver, batteryFilter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("UnspecifiedRegisterReceiverFlag")
            registerReceiver(screenReceiver, screenFilter)
            @Suppress("UnspecifiedRegisterReceiverFlag")
            registerReceiver(batteryReceiver, batteryFilter)
        }
    }

    override fun onSensorChanged(event: SensorEvent?) {
        if (event == null) return
        val kind = when (event.sensor.type) {
            Sensor.TYPE_ACCELEROMETER -> "accel"
            Sensor.TYPE_GYROSCOPE -> "gyro"
            Sensor.TYPE_HEART_RATE -> "heart_rate"
            Sensor.TYPE_STEP_COUNTER -> "steps"
            Sensor.TYPE_STEP_DETECTOR -> "step"
            Sensor.TYPE_LOW_LATENCY_OFFBODY_DETECT -> "offbody"
            else -> return
        }

        val values = JSONArray()
        for (v in event.values) {
            values.put(v.toDouble())
        }

        if (kind == "offbody" && event.values.isNotEmpty()) {
            // Standard Android: 0.0 = off-body, 1.0 = on-body
            val offBodyNow = event.values[0] == 0.0f
            if (offBodyNow != isOffBody) {
                isOffBody = offBodyNow
                updateHighPowerSensorState()
            }
        } else if (kind == "heart_rate" && event.values.isNotEmpty()) {
            val hr = event.values[0].toDouble()
            if (hr > 0.0) {
                lastHrBpm = hr
                lastHrSampleMs = System.currentTimeMillis()
                hrBurstValidCount += 1
                WatchFaceState.updateFromCollector(
                    context = this,
                    hrBpm = hr,
                    batteryPct = lastBatterySentPct.takeIf { it >= 0 },
                    localStepsDelta = 0L,
                    gpsMode = currentGpsMode(),
                    syncOk = latestHubReply != null,
                    hubReply = null,
                    broadcastComplications = true
                )
                // Early-exit PPG LED once 2 valid samples lock to conserve battery
                if (hrActive && hrBurstValidCount >= 2) {
                    stopHeartRateBurst()
                }
            }
        } else if (kind == "steps" && event.values.isNotEmpty()) {
            val total = event.values[0]
            if (lastStepCounterVal >= 0f && total > lastStepCounterVal) {
                val delta = (total - lastStepCounterVal).toLong()
                pendingStepsDelta += delta
                unpushedStepsDelta += delta
                if (unpushedStepsDelta >= 15L) {
                    val pushDelta = unpushedStepsDelta
                    unpushedStepsDelta = 0L
                    WatchFaceState.updateFromCollector(
                        context = this,
                        hrBpm = null,
                        batteryPct = lastBatterySentPct.takeIf { it >= 0 },
                        localStepsDelta = pushDelta,
                        gpsMode = currentGpsMode(),
                        syncOk = latestHubReply != null,
                        hubReply = null,
                        broadcastComplications = true
                    )
                }
            }
            lastStepCounterVal = total
        }

        val obj = JSONObject().apply {
            put("ts_ms", toWallClockMs(event.timestamp))
            put("kind", kind)
            put("values", values)
            put("accuracy", event.accuracy)
        }
        enqueueEvent(obj)
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {
        // No-op; per-sample accuracy is included on SensorEvent.
    }

    private fun toWallClockMs(sensorTimestampNs: Long): Long {
        val wallNow = System.currentTimeMillis()
        val elapsedMs = SystemClock.elapsedRealtime()
        return wallNow - (elapsedMs - sensorTimestampNs / 1_000_000L)
    }

    private fun enqueueEvent(obj: JSONObject) {
        var chunkToFlush: List<JSONObject>? = null
        synchronized(queueLock) {
            stagingQueue.addLast(obj)
            if (stagingQueue.size >= STAGING_FLUSH_THRESHOLD) {
                chunkToFlush = drainStagingLocked()
            }
        }
        chunkToFlush?.let { logBuffer.appendEvents(it) }
    }

    private fun drainStagingLocked(): List<JSONObject> {
        if (stagingQueue.isEmpty()) return emptyList()
        val list = ArrayList<JSONObject>(stagingQueue.size)
        while (stagingQueue.isNotEmpty()) {
            list.add(stagingQueue.removeFirst())
        }
        return list
    }

    private fun flushStagingToDiskLog() {
        val chunk = synchronized(queueLock) { drainStagingLocked() }
        if (chunk.isNotEmpty()) {
            logBuffer.appendEvents(chunk)
        }
    }

    private fun dumpAndResetLog(): Boolean {
        flushStagingToDiskLog()
        val config = HubConfig.load(this)
        var latestAlert: JSONObject? = null
        var anyOk = false
        try {
            wakeLock?.acquire(6_000L)
        } catch (_: Exception) {
        }
        try {
            // 1. Flush interactive 1-tap switches & AI verdicts FIRST so IMU backlog never delays switches.
            val prio = logBuffer.readPriorityBatch(100)
            if (prio.events.isNotEmpty()) {
                val prioAck = HubSender.sendEventsWithAck(config, prio.events, this)
                if (!prioAck.ok) {
                    WatchMenuCache.setPendingSyncCount(this, logBuffer.priorityCount())
                    return false
                }
                logBuffer.consumePriorityLines(prio.linesRead)
                WatchMenuCache.setPendingSyncCount(this, logBuffer.priorityCount())
                anyOk = true
                latestAlert = prioAck.alertJson
            }

            var imuBatchesSent = 0
            while (imuBatchesSent < MAX_BATCHES_PER_FLUSH) {
                val slice = logBuffer.readHeadBatch(MAX_BATCH_SIZE)
                if (slice.linesRead == 0 || slice.events.isEmpty()) {
                    if (slice.linesRead > 0) {
                        logBuffer.consumeHeadLines(slice.linesRead)
                    }
                    val now = System.currentTimeMillis()
                    if (!anyOk && (now - lastHubSuccessMs) >= DUMP_INTERVAL_ACTIVE_MS) {
                        val ping = JSONObject().apply {
                            put("ts_ms", now)
                            put("kind", "watchface_ping")
                            put("value", 1.0)
                        }
                        val pingAck = HubSender.sendEventsWithAck(config, listOf(ping), this)
                        if (pingAck.ok) {
                            anyOk = true
                            latestAlert = pingAck.alertJson
                        } else {
                            return false
                        }
                    }
                    break
                }

                val ack = HubSender.sendEventsWithAck(config, slice.events, this)
                if (!ack.ok) {
                    Log.w(TAG, "Log dump failed; keeping ${logBuffer.sizeBytes()} B on disk")
                    WatchFaceState.updateFromCollector(
                        context = this,
                        hrBpm = lastHrBpm.takeIf { it > 0.0 },
                        batteryPct = lastBatterySentPct.takeIf { it >= 0 },
                        localStepsDelta = pendingStepsDelta,
                        gpsMode = currentGpsMode(),
                        syncOk = false,
                        hubReply = null,
                        broadcastComplications = false
                    )
                    pendingStepsDelta = 0L
                    return false
                }
                logBuffer.consumeHeadLines(slice.linesRead)
                imuBatchesSent += 1
                anyOk = true
                latestAlert = ack.alertJson
            }
            if (anyOk) {
                lastHubSuccessMs = System.currentTimeMillis()
                latestHubReply = latestAlert
                WatchMenuCache.updateFromHubReply(this, latestAlert)
                updateWatchGpsPolicy(latestAlert)
                handleHubAlert(latestAlert)
                val uiAfter = WatchMenuCache.read(this)
                val allowBlock = uiAfter.localSwitchTsMs == 0L ||
                    (latestAlert?.optLong("active_start_ms", 0L) ?: 0L) >= uiAfter.localSwitchTsMs
                val freshLocalHr = lastHrBpm.takeIf {
                    it > 0.0 && (System.currentTimeMillis() - lastHrSampleMs) < 300_000L
                }
                WatchFaceState.updateFromCollector(
                    context = this,
                    hrBpm = freshLocalHr,
                    batteryPct = lastBatterySentPct.takeIf { it >= 0 },
                    localStepsDelta = pendingStepsDelta,
                    gpsMode = currentGpsMode(),
                    syncOk = true,
                    hubReply = latestAlert,
                    broadcastComplications = true,
                    allowBlockOverwrite = allowBlock
                )
                pendingStepsDelta = 0L
                unpushedStepsDelta = 0L
                Log.i(TAG, "Log dumped & reset (remaining=${logBuffer.sizeBytes()} B)")
            }
            return true
        } finally {
            try {
                if (wakeLock?.isHeld == true) {
                    wakeLock?.release()
                }
            } catch (_: Exception) {
            }
        }
    }

    private fun currentGpsMode(): String {
        val staticZone = latestHubReply?.optString("static_zone", "") ?: ""
        val gpsSuppressed = latestHubReply?.optBoolean("gps_suppressed", false) ?: false
        return when {
            isCharging -> "charging"
            gpsSuppressed && staticZone.isNotEmpty() -> staticZone
            gpsActive -> "watch_gps"
            latestHubReply?.optBoolean("phone_gps_active", false) == true -> "phone_gps"
            else -> "standby"
        }
    }

    @SuppressLint("MissingPermission")
    private fun isPhoneConnectedNearby(): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        return try {
            val bm = getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager ?: return false
            bm.getConnectedDevices(BluetoothProfile.GATT).isNotEmpty() ||
                bm.getConnectedDevices(BluetoothProfile.GATT_SERVER).isNotEmpty()
        } catch (_: Exception) {
            false
        }
    }

    private fun updateWatchGpsPolicy(hubReply: JSONObject?) {
        val workoutActive = hubReply?.optBoolean("workout_active", false) ?: false
        val phoneGpsActive = hubReply?.optBoolean("phone_gps_active", false) ?: false
        val gpsSuppressed = hubReply?.optBoolean("gps_suppressed", false) ?: false

        if (!workoutActive || gpsSuppressed || isCharging) {
            workoutActiveSinceMs = 0L
            stopWatchGpsFallback()
            return
        }

        val now = System.currentTimeMillis()
        if (workoutActiveSinceMs == 0L) {
            workoutActiveSinceMs = now
        }

        // Prefer Phone GPS when Phone is reporting GPS or connected nearby; fallback to Watch after 10s grace
        if (phoneGpsActive) {
            stopWatchGpsFallback()
            return
        }

        val elapsedSinceWorkout = now - workoutActiveSinceMs
        if (!isPhoneConnectedNearby() || elapsedSinceWorkout >= 10_000L) {
            startWatchGpsFallback()
        }
    }

    @SuppressLint("MissingPermission")
    private fun startWatchGpsFallback() {
        if (gpsActive) return
        val hasLoc = checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
            checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
        if (!hasLoc) return
        val lm = locationManager ?: return
        try {
            if (lm.isProviderEnabled(LocationManager.GPS_PROVIDER)) {
                lm.requestLocationUpdates(
                    LocationManager.GPS_PROVIDER,
                    5_000L,
                    10f,
                    watchLocationListener,
                    Looper.getMainLooper()
                )
                gpsActive = true
                Log.i(TAG, "Watch GPS fallback active (Phone GPS not detected nearby)")
            }
        } catch (e: Exception) {
            Log.w(TAG, "Failed starting watch GPS: ${e.message}")
        }
    }

    private fun stopWatchGpsFallback() {
        if (!gpsActive) return
        gpsActive = false
        try {
            locationManager?.removeUpdates(watchLocationListener)
            Log.i(TAG, "Watch GPS paused")
        } catch (_: Exception) {
        }
    }

    private fun handleHubAlert(alert: JSONObject?) {
        val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (alert == null) {
            trackedAlertId = null
            notifiedAlertId = null
            manager.cancel(ALERT_NOTIFICATION_ID)
            return
        }
        val infId = alert.optString("inference_id", "")
        if (infId.isEmpty()) return
        val now = System.currentTimeMillis()
        if (trackedAlertId != infId) {
            trackedAlertId = infId
            trackedAlertFirstSeenMs = now
        }
        if (notifiedAlertId == infId) return

        val prioId = alert.optString("priority_device_id", "")
        val isWatchPriority = prioId.startsWith("watch-")
        if (!isWatchPriority && now - trackedAlertFirstSeenMs < PRIORITY_GRACE_MS) {
            return
        }

        notifiedAlertId = infId
        val title = alert.optString("title", alert.optString("label", "Activity"))
        val label = alert.optString("label", title)
        val from = alert.optString("from_label", "idle")
        val confPct = Math.round(alert.optDouble("confidence", 0.0) * 100.0)
        val prioNote = if (isWatchPriority) {
            "Priority: Watch"
        } else {
            val pname = alert.optString("priority_device_name", "another device")
            "Priority: $pname"
        }

        val acceptIntent = PendingIntent.getService(
            this,
            101,
            Intent(this, CollectorService::class.java).apply {
                action = ACTION_ALERT_DECISION
                putExtra(EXTRA_INFERENCE_ID, infId)
                putExtra(EXTRA_LABEL, label)
                putExtra(EXTRA_ACCEPT, true)
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val rejectIntent = PendingIntent.getService(
            this,
            102,
            Intent(this, CollectorService::class.java).apply {
                action = ACTION_ALERT_DECISION
                putExtra(EXTRA_INFERENCE_ID, infId)
                putExtra(EXTRA_LABEL, label)
                putExtra(EXTRA_ACCEPT, false)
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val notif = Notification.Builder(this, ALERT_CHANNEL_ID)
            .setContentTitle("Switch to $title? ($confPct%)")
            .setContentText("$from -> $title · $prioNote")
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setAutoCancel(true)
            .addAction(
                Notification.Action.Builder(null, "Accept", acceptIntent).build()
            )
            .addAction(
                Notification.Action.Builder(null, "Wrong label", rejectIntent).build()
            )
            .build()
        manager.notify(ALERT_NOTIFICATION_ID, notif)

        try {
            val vib = getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
            if (isWatchPriority) {
                vib?.vibrate(VibrationEffect.createWaveform(longArrayOf(0, 140, 80, 180), -1))
            } else {
                vib?.vibrate(VibrationEffect.createOneShot(120, VibrationEffect.DEFAULT_AMPLITUDE))
            }
        } catch (_: Exception) {
        }
    }

    private fun createNotificationChannel() {
        val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Kronis Sensor Telemetry",
            NotificationManager.IMPORTANCE_LOW
        )
        manager.createNotificationChannel(channel)

        val alertChannel = NotificationChannel(
            ALERT_CHANNEL_ID,
            "Kronis Block Change Alerts",
            NotificationManager.IMPORTANCE_HIGH
        ).apply {
            enableVibration(true)
        }
        manager.createNotificationChannel(alertChannel)
    }

    private fun buildNotification(text: String): Notification {
        val launchIntent = Intent(this, MainActivity::class.java)
        val pending = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("Kronis Watch Collector")
            .setContentText(text)
            .setSmallIcon(android.R.drawable.ic_menu_compass)
            .setContentIntent(pending)
            .setOngoing(true)
            .build()
    }
}
