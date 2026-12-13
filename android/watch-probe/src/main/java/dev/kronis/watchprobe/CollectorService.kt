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
        private const val FLUSH_INTERVAL_ACTIVE_MS = 30_000L
        private const val FLUSH_INTERVAL_IDLE_MS = 120_000L
        private const val FLUSH_BACKOFF_MS = 60_000L
        private const val HR_SAMPLE_WINDOW_MS = 25_000L
        private const val HR_CYCLE_INTERVAL_MS = 180_000L
        private const val SENSOR_FIFO_IMU_US = 15_000_000 // 15s hardware sensor FIFO batch
        private const val SENSOR_FIFO_LOW_US = 30_000_000 // 30s hardware sensor FIFO batch
        private const val PRIORITY_GRACE_MS = 8_000L
        private const val MAX_EVENTS = 50_000
        private const val MAX_BATCH_SIZE = 2_000

        private const val TYPE_WRIST_TILT_GESTURE = 26
        private const val TYPE_SIGNIFICANT_MOTION = 17

        const val ACTION_START = "dev.kronis.watchprobe.action.START"
        const val ACTION_STOP = "dev.kronis.watchprobe.action.STOP"
        const val ACTION_ALERT_DECISION = "dev.kronis.watchprobe.action.ALERT_DECISION"
        const val EXTRA_INFERENCE_ID = "inference_id"
        const val EXTRA_LABEL = "label"
        const val EXTRA_ACCEPT = "accept"

        @Volatile
        var isRunning: Boolean = false
            private set
    }

    private lateinit var sensorManager: SensorManager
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
    private var highPowerRegistered: Boolean = false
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
    private var lastStepCounterVal: Float = -1f
    @Volatile
    private var pendingStepsDelta: Long = 0L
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
    private val eventQueue = ArrayDeque<JSONObject>(1024)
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
                    hubReply = null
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

    private val flushRunnable = object : Runnable {
        override fun run() {
            val ok = flushPendingEvents()
            val nextDelay = when {
                !ok -> FLUSH_BACKOFF_MS
                isOffBody || isCharging -> FLUSH_INTERVAL_IDLE_MS
                else -> FLUSH_INTERVAL_ACTIVE_MS
            }
            flushHandler?.postDelayed(this, nextDelay)
        }
    }

    override fun onCreate() {
        super.onCreate()
        sensorManager = getSystemService(Context.SENSOR_SERVICE) as SensorManager
        locationManager = getSystemService(Context.LOCATION_SERVICE) as? LocationManager
        createNotificationChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopCollector()
            stopSelf()
            return START_NOT_STICKY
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
                enqueueEvent(ev)
                flushHandler?.post { flushPendingEvents() }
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
        val notification = buildNotification("Streaming telemetry to :11210")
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
        // Do NOT hold wakeLock continuously; acquire briefly only during Wi-Fi flushes.
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "kronis:collector").apply {
            setReferenceCounted(false)
        }

        val bm = getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
        isCharging = bm?.isCharging == true

        sensorThread = HandlerThread("kronis-sensors").also { it.start() }
        sensorHandler = Handler(sensorThread!!.looper)

        flushThread = HandlerThread("kronis-flush").also { it.start() }
        flushHandler = Handler(flushThread!!.looper)

        registerLowPowerSensors()
        updateHighPowerSensorState()
        registerSystemReceivers()

        flushHandler?.postDelayed(flushRunnable, 3_000L)
        flushHandler?.postDelayed(hrStartRunnable, 2_000L)
        Log.i(TAG, "Low-power collector started (activeSensors=$activeSensorsCount, charging=$isCharging)")
    }

    private fun stopCollector() {
        if (!isRunning) return
        isRunning = false

        flushHandler?.removeCallbacks(flushRunnable)
        flushHandler?.removeCallbacks(hrStartRunnable)
        flushHandler?.removeCallbacks(hrStopRunnable)
        stopWatchGpsFallback()
        stopHeartRateBurst()
        flushPendingEvents()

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

    private fun registerLowPowerSensors() {
        val handler = sensorHandler ?: return
        activeSensorsCount = 0

        registerSensor(Sensor.TYPE_STEP_COUNTER, SensorManager.SENSOR_DELAY_NORMAL, SENSOR_FIFO_LOW_US)
        registerSensor(Sensor.TYPE_LOW_LATENCY_OFFBODY_DETECT, SensorManager.SENSOR_DELAY_NORMAL, 0)
        registerSensor(TYPE_WRIST_TILT_GESTURE, SensorManager.SENSOR_DELAY_NORMAL, SENSOR_FIFO_LOW_US)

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

        Log.d(TAG, "Registered low-power sensors on ${handler.looper.thread.name}")
    }

    private fun updateHighPowerSensorState() {
        val shouldRun = isRunning && !isOffBody && !isCharging
        if (shouldRun && !highPowerRegistered) {
            highPowerRegistered = true
            // 10 Hz Accel, 10 Hz Gyro, 2 Hz GameRotationVector batched in Sensor Hub FIFO for 15s
            registerSensor(Sensor.TYPE_ACCELEROMETER, 100_000, SENSOR_FIFO_IMU_US)
            registerSensor(Sensor.TYPE_GYROSCOPE, 100_000, SENSOR_FIFO_IMU_US)
            registerSensor(Sensor.TYPE_GAME_ROTATION_VECTOR, 500_000, SENSOR_FIFO_IMU_US)
            startHeartRateBurst()
            Log.i(TAG, "On-body IMU resumed (FIFO=15s, 10Hz)")
        } else if (!shouldRun && highPowerRegistered) {
            highPowerRegistered = false
            unregisterSensorType(Sensor.TYPE_ACCELEROMETER)
            unregisterSensorType(Sensor.TYPE_GYROSCOPE)
            unregisterSensorType(Sensor.TYPE_GAME_ROTATION_VECTOR)
            stopHeartRateBurst()
            Log.i(TAG, "Off-body/charging detected; paused IMU & HR sensors for battery")
        }
    }

    private fun startHeartRateBurst() {
        if (!isRunning || isOffBody || isCharging || hrActive) return
        val handler = sensorHandler ?: return
        val hrSensor = sensorManager.getDefaultSensor(Sensor.TYPE_HEART_RATE) ?: return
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
            Sensor.TYPE_GAME_ROTATION_VECTOR -> "rot"
            Sensor.TYPE_HEART_RATE -> "heart_rate"
            Sensor.TYPE_STEP_COUNTER -> "steps"
            Sensor.TYPE_STEP_DETECTOR -> "step"
            Sensor.TYPE_LOW_LATENCY_OFFBODY_DETECT -> "offbody"
            TYPE_WRIST_TILT_GESTURE -> "wrist_tilt"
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
                WatchFaceState.updateFromCollector(
                    context = this,
                    hrBpm = hr,
                    batteryPct = lastBatterySentPct.takeIf { it >= 0 },
                    localStepsDelta = 0L,
                    gpsMode = currentGpsMode(),
                    syncOk = latestHubReply != null,
                    hubReply = null
                )
            }
        } else if (kind == "steps" && event.values.isNotEmpty()) {
            val total = event.values[0]
            if (lastStepCounterVal >= 0f && total > lastStepCounterVal) {
                pendingStepsDelta += (total - lastStepCounterVal).toLong()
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
        synchronized(queueLock) {
            while (eventQueue.size >= MAX_EVENTS) {
                eventQueue.removeFirst()
            }
            eventQueue.addLast(obj)
        }
    }

    private fun flushPendingEvents(): Boolean {
        val config = HubConfig.load(this)
        var latestAlert: JSONObject? = null
        var anyOk = false
        try {
            wakeLock?.acquire(5_000L)
        } catch (_: Exception) {
        }
        try {
            while (true) {
                val batch = ArrayList<JSONObject>(MAX_BATCH_SIZE)
                synchronized(queueLock) {
                    while (batch.size < MAX_BATCH_SIZE && eventQueue.isNotEmpty()) {
                        batch.add(eventQueue.removeFirst())
                    }
                }
                if (batch.isEmpty()) break

                val ack = HubSender.sendEventsWithAck(config, batch)
                if (!ack.ok) {
                    requeueFront(batch)
                    Log.w(TAG, "Flush failed; requeued ${batch.size} events (queue=${queueSize()})")
                    WatchFaceState.updateFromCollector(
                        context = this,
                        hrBpm = lastHrBpm.takeIf { it > 0.0 },
                        batteryPct = lastBatterySentPct.takeIf { it >= 0 },
                        localStepsDelta = pendingStepsDelta,
                        gpsMode = currentGpsMode(),
                        syncOk = false,
                        hubReply = null
                    )
                    pendingStepsDelta = 0L
                    return false
                }
                anyOk = true
                latestAlert = ack.alertJson
            }
            if (anyOk) {
                latestHubReply = latestAlert
                updateWatchGpsPolicy(latestAlert)
                handleHubAlert(latestAlert)
                WatchFaceState.updateFromCollector(
                    context = this,
                    hrBpm = lastHrBpm.takeIf { it > 0.0 },
                    batteryPct = lastBatterySentPct.takeIf { it >= 0 },
                    localStepsDelta = pendingStepsDelta,
                    gpsMode = currentGpsMode(),
                    syncOk = true,
                    hubReply = latestAlert
                )
                pendingStepsDelta = 0L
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

    private fun requeueFront(batch: List<JSONObject>) {
        synchronized(queueLock) {
            for (i in batch.size - 1 downTo 0) {
                if (eventQueue.size < MAX_EVENTS) {
                    eventQueue.addFirst(batch[i])
                }
            }
        }
    }

    private fun queueSize(): Int {
        synchronized(queueLock) {
            return eventQueue.size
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
