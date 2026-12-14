package org.dr42.kronis

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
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
        private const val NOTIF_ID = 4210

        @Volatile
        var isRunning: Boolean = false
            private set

        @Volatile
        private var nativeLoaded: Boolean = false

        @JvmStatic
        external fun nativeStartDaemon(dataDir: String): Boolean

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

    private val locationListener = LocationListener { loc ->
        onPhoneLocationFix(loc)
    }

    override fun onCreate() {
        super.onCreate()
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

        if (!isRunning) {
            isRunning = true
            startNativeDaemon()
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
        }, 8, 300, TimeUnit.SECONDS)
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
                KronisWidgetProvider.refreshAllWidgets(appCtx)
            } catch (_: Throwable) {
            }
        }
    }

    private fun startWidgetAndGpsLoop() {
        widgetRefreshFuture?.cancel(false)
        val appCtx = applicationContext
        widgetRefreshFuture = scheduler.scheduleWithFixedDelay({
            try {
                val raw = KronisWidgetProvider.httpCall("GET", "/status")
                if (raw != null) {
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

                    val insideStatic = isLastKnownInsideStaticZone(zones)
                    if (workoutActive && gpsTrackingEnabled && !suppressedByPolicy && !insideStatic) {
                        startPhoneGpsIfPermitted()
                    } else {
                        stopPhoneGps()
                    }
                }

                val pm = appCtx.getSystemService(Context.POWER_SERVICE) as PowerManager
                if (pm.isInteractive) {
                    KronisWidgetProvider.refreshAllWidgets(appCtx)
                }
            } catch (_: Throwable) {
            }
        }, 5, 6, TimeUnit.SECONDS)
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
        }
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
