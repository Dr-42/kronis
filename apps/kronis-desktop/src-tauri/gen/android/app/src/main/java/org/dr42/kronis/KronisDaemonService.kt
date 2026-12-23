package org.dr42.kronis

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

class KronisDaemonService : Service() {

    companion object {
        private const val CHANNEL_ID = "kronis_daemon_channel"
        private const val ALERT_CHANNEL_ID = "kronis_suggestion_alerts"
        private const val NOTIF_ID = 4210
        private const val ALERT_NOTIFICATION_ID = 4202
        private const val ACTION_RESOLVE_ALERT = "org.dr42.kronis.ACTION_RESOLVE_ALERT"
        private const val EXTRA_INF_ID = "inf_id"
        private const val EXTRA_ACCEPT = "accept"

        @Volatile
        var isRunning: Boolean = false
            private set

        @Volatile
        private var nativeLoaded: Boolean = false

        @Volatile
        private var uiForeground: Boolean = false

        @Volatile
        private var activeInstance: KronisDaemonService? = null

        @JvmStatic
        external fun nativeStartDaemon(dataDir: String): Boolean

        @JvmStatic
        external fun nativeSetPowerState(
            screenOn: Boolean,
            wifiConnected: Boolean,
            uiForeground: Boolean
        )

        fun setUiForeground(foreground: Boolean) {
            if (uiForeground == foreground) return
            uiForeground = foreground
            activeInstance?.pushNativePowerState()
        }

        fun ensureStarted(context: Context) {
            val intent = Intent(context.applicationContext, KronisDaemonService::class.java)
            try {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    context.applicationContext.startForegroundService(intent)
                } else {
                    context.applicationContext.startService(intent)
                }
            } catch (_: Throwable) {
                // Background start restrictions on Android 12+ may defer until foreground/boot.
            }
        }
    }

    private data class StaticZoneRule(
        val name: String,
        val lat: Double,
        val lon: Double,
        val radiusM: Double
    )

    private val scheduler = Executors.newScheduledThreadPool(2)
    private var btBridge: KronisBluetoothHubBridge? = null
    private var widgetRefreshFuture: ScheduledFuture<*>? = null
    private var healthConnectFuture: ScheduledFuture<*>? = null
    private var locationManager: LocationManager? = null
    @Volatile
    private var gpsActive: Boolean = false
    @Volatile
    private var staticZones: List<StaticZoneRule> = emptyList()
    @Volatile
    private var gpsTrackingEnabled: Boolean = true
    @Volatile
    private var workoutActive: Boolean = false
    @Volatile
    private var lastPostedAlertId: String? = null
    @Volatile
    private var lastAlertFirstSeenLocalMs: Long = 0L
    @Volatile
    private var screenInteractive: Boolean = true
    @Volatile
    private var wifiConnected: Boolean = true
    @Volatile
    private var lastPushedStateMask: Int = -1
    @Volatile
    private var lastPollEpochMs: Long = 0L
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    private val screenReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            val action = intent?.action ?: return
            val interactive = action != Intent.ACTION_SCREEN_OFF
            screenInteractive = interactive
            pushNativePowerState()
            if (interactive) {
                val now = System.currentTimeMillis()
                val hasWidgets = KronisWidgetProvider.hasPlacedWidgets(applicationContext)
                if ((hasWidgets || workoutActive) && now - lastPollEpochMs >= 8_000L) {
                    scheduleImmediatePoll(300L)
                }
            }
        }
    }

    private val locationListener = LocationListener { loc ->
        onPhoneLocationFix(loc)
    }

    override fun onCreate() {
        super.onCreate()
        KronisWidgetProvider.initContext(applicationContext)
        locationManager = getSystemService(Context.LOCATION_SERVICE) as? LocationManager
        createChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val notification = buildNotification("Mesh, health & widget daemon active")
        if (Build.VERSION.SDK_INT >= 34) {
            val baseType = ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
            val desiredTypes = if (hasLocationPermission()) {
                baseType or ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION
            } else {
                baseType
            }
            try {
                startForeground(NOTIF_ID, notification, desiredTypes)
            } catch (_: SecurityException) {
                // Background start (boot/package-replaced) cannot claim foreground-only location; keep hub alive.
                startForeground(NOTIF_ID, notification, baseType)
            }
        } else if (Build.VERSION.SDK_INT >= 29) {
            val desiredTypes = if (hasLocationPermission()) {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC or ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION
            } else {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
            }
            try {
                startForeground(NOTIF_ID, notification, desiredTypes)
            } catch (_: SecurityException) {
                startForeground(NOTIF_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
            }
        } else {
            startForeground(NOTIF_ID, notification)
        }

        if (intent?.action == ACTION_RESOLVE_ALERT) {
            val infId = intent.getStringExtra(EXTRA_INF_ID) ?: ""
            val accept = intent.getBooleanExtra(EXTRA_ACCEPT, true)
            cancelSuggestionNotification()
            if (infId.isNotEmpty()) {
                val enc = java.net.URLEncoder.encode(infId, "UTF-8")
                val appCtx = applicationContext
                scheduler.execute {
                    KronisWidgetProvider.httpCall("POST", "/resolve?id=$enc&accept=$accept")
                    KronisWidgetProvider.refreshAllWidgets(appCtx)
                }
            }
        }

        if (!isRunning) {
            isRunning = true
            activeInstance = this
            updateInitialPowerState()
            registerPowerMonitors()
            startNativeDaemon()
            btBridge = KronisBluetoothHubBridge(applicationContext).also { it.start() }
            startWidgetAndGpsLoop()
            startHealthConnectSyncLoop()
        }
        return START_STICKY
    }

    private fun startHealthConnectSyncLoop() {
        healthConnectFuture?.cancel(false)
        val appCtx = applicationContext
        healthConnectFuture = scheduler.scheduleWithFixedDelay({
            try {
                val synced = HealthConnectSync.syncIfPermitted(appCtx)
                if (synced > 0) {
                    KronisWidgetProvider.refreshAllWidgets(appCtx)
                }
            } catch (t: Throwable) {
                android.util.Log.e("KRONIS_HC", "HealthConnect sync loop error", t)
            }
        }, 12, 900, TimeUnit.SECONDS)
    }

    private fun startNativeDaemon() {
        val appCtx = applicationContext
        scheduler.execute {
            try {
                if (!nativeLoaded) {
                    System.loadLibrary("kronis_desktop_lib")
                    nativeLoaded = true
                }
                val dataDir = appCtx.applicationInfo.dataDir
                nativeStartDaemon(dataDir)
                pushNativePowerState()
                KronisWidgetProvider.refreshAllWidgets(appCtx)
            } catch (_: Throwable) {
            }
        }
    }

    private fun updateInitialPowerState() {
        val pm = getSystemService(Context.POWER_SERVICE) as? PowerManager
        screenInteractive = pm?.isInteractive ?: true
        wifiConnected = detectWifiConnected()
        pushNativePowerState()
    }

    private fun detectWifiConnected(): Boolean {
        return try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return false
            val net = cm.activeNetwork ?: return false
            val caps = cm.getNetworkCapabilities(net) ?: return false
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
        } catch (_: Throwable) {
            false
        }
    }

    private fun pushNativePowerState() {
        if (!nativeLoaded) return
        val mask =
            (if (screenInteractive) 1 else 0) or
                (if (wifiConnected) 2 else 0) or
                (if (uiForeground) 4 else 0)
        if (mask == lastPushedStateMask) return
        lastPushedStateMask = mask
        try {
            nativeSetPowerState(screenInteractive, wifiConnected, uiForeground)
        } catch (_: Throwable) {
        }
    }

    private fun registerPowerMonitors() {
        try {
            val filter = IntentFilter().apply {
                addAction(Intent.ACTION_SCREEN_ON)
                addAction(Intent.ACTION_SCREEN_OFF)
                addAction(Intent.ACTION_USER_PRESENT)
            }
            registerReceiver(screenReceiver, filter)
        } catch (_: Throwable) {
        }
        try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    wifiConnected = detectWifiConnected()
                    pushNativePowerState()
                }
                override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                    val nowWifi = caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                        caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
                    if (nowWifi != wifiConnected) {
                        wifiConnected = nowWifi
                        pushNativePowerState()
                    }
                }
                override fun onLost(network: Network) {
                    wifiConnected = detectWifiConnected()
                    pushNativePowerState()
                }
            }
            networkCallback = cb
            cm.registerDefaultNetworkCallback(cb)
        } catch (_: Throwable) {
        }
    }

    private fun scheduleImmediatePoll(delayMs: Long) {
        widgetRefreshFuture?.cancel(false)
        widgetRefreshFuture = scheduler.schedule({
            runAdaptivePollCycle()
        }, delayMs, TimeUnit.MILLISECONDS)
    }

    private fun startWidgetAndGpsLoop() {
        scheduleImmediatePoll(4_000L)
    }

    private fun runAdaptivePollCycle() {
        if (!isRunning) return
        val appCtx = applicationContext
        lastPollEpochMs = System.currentTimeMillis()
        val pm = appCtx.getSystemService(Context.POWER_SERVICE) as? PowerManager
        val isScreenOn = pm?.isInteractive ?: screenInteractive
        if (screenInteractive != isScreenOn) {
            screenInteractive = isScreenOn
            pushNativePowerState()
        }
        val hasWidgets = KronisWidgetProvider.hasPlacedWidgets(appCtx)
        var statusRaw: String? = null
        try {
            val useFullStatus = isScreenOn && hasWidgets
            val endpoint = if (useFullStatus) "/status" else "/lite-status"
            val raw = KronisWidgetProvider.httpCall("GET", endpoint)
            if (raw != null) {
                if (useFullStatus) statusRaw = raw
                val root = JSONObject(raw)
                workoutActive = root.optBoolean("workout_active", false)
                gpsTrackingEnabled = root.optBoolean("gps_tracking_enabled", true)
                val suppressedByPolicy = root.optBoolean("gps_suppressed", false)

                val zones = mutableListOf<StaticZoneRule>()
                val arr = root.optJSONArray("static_zones")
                if (arr != null) {
                    for (i in 0 until arr.length()) {
                        val obj = arr.optJSONObject(i) ?: continue
                        zones.add(
                            StaticZoneRule(
                                name = obj.optString("name", "Home"),
                                lat = obj.optDouble("lat", 0.0),
                                lon = obj.optDouble("lon", 0.0),
                                radiusM = obj.optDouble("radius_m", 150.0)
                            )
                        )
                    }
                }
                staticZones = zones

                val alertObj = root.optJSONObject("pending_alert")
                syncSuggestionNotification(alertObj)

                val insideStatic = isLastKnownInsideStaticZone(zones)
                if (workoutActive && gpsTrackingEnabled && !suppressedByPolicy && !insideStatic) {
                    startPhoneGpsIfPermitted()
                } else {
                    stopPhoneGps()
                }
            }

            if (isScreenOn && hasWidgets) {
                if (statusRaw != null) {
                    KronisWidgetProvider.refreshWidgetsFromJson(appCtx, statusRaw)
                } else {
                    KronisWidgetProvider.refreshAllWidgets(appCtx)
                }
            }
        } catch (_: Throwable) {
        }
        val nextDelayMs = when {
            isScreenOn && hasWidgets -> 60_000L
            isScreenOn -> 120_000L
            workoutActive && gpsTrackingEnabled -> 20_000L
            else -> 600_000L
        }
        if (isRunning) {
            widgetRefreshFuture = scheduler.schedule({
                runAdaptivePollCycle()
            }, nextDelayMs, TimeUnit.MILLISECONDS)
        }
    }

    private fun hasLocationPermission(): Boolean {
        return ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_FINE_LOCATION) ==
            PackageManager.PERMISSION_GRANTED ||
            ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_COARSE_LOCATION) ==
            PackageManager.PERMISSION_GRANTED
    }

    @SuppressLint("MissingPermission")
    private fun isLastKnownInsideStaticZone(zones: List<StaticZoneRule>): Boolean {
        if (zones.isEmpty() || !hasLocationPermission()) return false
        val lm = locationManager ?: return false
        val providers = listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER)
        for (p in providers) {
            val loc = try {
                lm.getLastKnownLocation(p)
            } catch (_: Throwable) {
                null
            } ?: continue
            if (System.currentTimeMillis() - loc.time <= 180_000L && matchesStaticZone(loc, zones) != null) {
                return true
            }
        }
        return false
    }

    @SuppressLint("MissingPermission")
    private fun startPhoneGpsIfPermitted() {
        if (gpsActive || !hasLocationPermission()) return
        val lm = locationManager ?: return
        gpsActive = true
        try {
            if (lm.isProviderEnabled(LocationManager.GPS_PROVIDER)) {
                lm.requestLocationUpdates(
                    LocationManager.GPS_PROVIDER,
                    4_000L,
                    8f,
                    locationListener,
                    Looper.getMainLooper()
                )
            }
            if (lm.isProviderEnabled(LocationManager.NETWORK_PROVIDER)) {
                lm.requestLocationUpdates(
                    LocationManager.NETWORK_PROVIDER,
                    10_000L,
                    25f,
                    locationListener,
                    Looper.getMainLooper()
                )
            }
        } catch (_: Throwable) {
            gpsActive = false
        }
    }

    private fun stopPhoneGps() {
        if (!gpsActive) return
        gpsActive = false
        try {
            locationManager?.removeUpdates(locationListener)
        } catch (_: Throwable) {
        }
    }

    private fun onPhoneLocationFix(loc: Location) {
        val zone = matchesStaticZone(loc, staticZones)
        val eleParam = if (loc.hasAltitude()) "&ele=${loc.altitude}" else ""
        val speedParam = if (loc.hasSpeed()) "&speed=${loc.speed}" else ""
        val q = "/gps?lat=${loc.latitude}&lon=${loc.longitude}&ts_ms=${loc.time}&provider=phone$eleParam$speedParam"
        scheduler.execute {
            KronisWidgetProvider.httpCall("POST", q)
            if (zone != null || !workoutActive || !gpsTrackingEnabled) {
                stopPhoneGps()
            }
        }
    }

    private fun matchesStaticZone(loc: Location, zones: List<StaticZoneRule>): StaticZoneRule? {
        for (z in zones) {
            if (haversineMeters(loc.latitude, loc.longitude, z.lat, z.lon) <= z.radiusM.coerceAtLeast(25.0)) {
                return z
            }
        }
        return null
    }

    private fun haversineMeters(lat1: Double, lon1: Double, lat2: Double, lon2: Double): Double {
        val r = 6_371_000.0
        val dLat = Math.toRadians(lat2 - lat1)
        val dLon = Math.toRadians(lon2 - lon1)
        val a = sin(dLat / 2.0).pow(2) +
            cos(Math.toRadians(lat1)) * cos(Math.toRadians(lat2)) * sin(dLon / 2.0).pow(2)
        val c = 2.0 * atan2(sqrt(a), sqrt(1.0 - a))
        return r * c
    }

    override fun onDestroy() {
        isRunning = false
        if (activeInstance === this) {
            activeInstance = null
        }
        try {
            unregisterReceiver(screenReceiver)
        } catch (_: Throwable) {
        }
        try {
            val cb = networkCallback
            if (cb != null) {
                val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                cm?.unregisterNetworkCallback(cb)
            }
        } catch (_: Throwable) {
        }
        networkCallback = null
        btBridge?.stop()
        btBridge = null
        stopPhoneGps()
        widgetRefreshFuture?.cancel(false)
        scheduler.shutdownNow()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun createChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val ch = NotificationChannel(
                CHANNEL_ID,
                "Kronis Background Daemon",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "Keeps Kronis widget, smart GPS & mesh sync active in background"
                setShowBadge(false)
            }
            manager.createNotificationChannel(ch)

            val alertCh = NotificationChannel(
                ALERT_CHANNEL_ID,
                "Kronis Activity Suggestions",
                NotificationManager.IMPORTANCE_HIGH
            ).apply {
                description = "Activity switch prompts synced across your mesh"
                setShowBadge(true)
            }
            manager.createNotificationChannel(alertCh)
        }
    }

    private fun syncSuggestionNotification(alertObj: JSONObject?) {
        if (alertObj == null) {
            if (lastPostedAlertId != null) {
                cancelSuggestionNotification()
            }
            return
        }
        val infId = alertObj.optString("inference_id", "")
        if (infId.isEmpty()) {
            cancelSuggestionNotification()
            return
        }
        val isPrio = alertObj.optBoolean("is_this_device_priority", true)
        val nowMs = System.currentTimeMillis()
        if (lastPostedAlertId != infId) {
            if (lastAlertFirstSeenLocalMs == 0L) {
                lastAlertFirstSeenLocalMs = nowMs
            }
            val ready = isPrio || (nowMs - lastAlertFirstSeenLocalMs >= 15_000L)
            if (!ready) return

            val title = alertObj.optString("title", "Activity")
            val fromLabel = alertObj.optString("from_label", "Idle").ifBlank { "Idle" }
            val pct = Math.round(alertObj.optDouble("confidence", 0.0) * 100.0)
            val prioName = alertObj.optString("priority_device_name", "")
            val prioNote = if (isPrio) "Priority device" else if (prioName.isNotBlank()) "Synced ($prioName)" else "Synced alert"

            val openIntent = Intent(this, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            }
            val openPi = PendingIntent.getActivity(
                this,
                4200,
                openIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val acceptIntent = Intent(this, KronisDaemonService::class.java).apply {
                action = ACTION_RESOLVE_ALERT
                putExtra(EXTRA_INF_ID, infId)
                putExtra(EXTRA_ACCEPT, true)
            }
            val acceptPi = PendingIntent.getService(
                this,
                4203,
                acceptIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val rejectIntent = Intent(this, KronisDaemonService::class.java).apply {
                action = ACTION_RESOLVE_ALERT
                putExtra(EXTRA_INF_ID, infId)
                putExtra(EXTRA_ACCEPT, false)
            }
            val rejectPi = PendingIntent.getService(
                this,
                4204,
                rejectIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val publicNotif = NotificationCompat.Builder(this, ALERT_CHANNEL_ID)
                .setSmallIcon(R.mipmap.ic_launcher)
                .setContentTitle("Kronis suggestion ready")
                .setContentText("Unlock phone to review activity suggestion")
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setAutoCancel(true)
                .build()

            val notif = NotificationCompat.Builder(this, ALERT_CHANNEL_ID)
                .setSmallIcon(R.mipmap.ic_launcher)
                .setContentTitle("Switch to $title? ($pct%)")
                .setContentText("$fromLabel → $title · $prioNote")
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setPublicVersion(publicNotif)
                .setContentIntent(openPi)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .addAction(0, "Accept", acceptPi)
                .addAction(0, "Wrong label", rejectPi)
                .build()

            val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            manager.notify(ALERT_NOTIFICATION_ID, notif)
            lastPostedAlertId = infId
        }
    }

    private fun cancelSuggestionNotification() {
        lastPostedAlertId = null
        lastAlertFirstSeenLocalMs = 0L
        val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        manager.cancel(ALERT_NOTIFICATION_ID)
    }

    private fun buildNotification(text: String): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        }
        val pi = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle("Kronis Exocortex")
            .setContentText(text)
            .setOngoing(true)
            .setSilent(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setContentIntent(pi)
            .build()
    }
}
