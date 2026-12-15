package dev.kronis.watchprobe

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.net.Inet4Address
import java.util.UUID
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Zero-config discovery for Watch -> Phone/Mesh Telemetry Hub transport:
 * - Paired Bluetooth Companion RFCOMM SPP ([KRONIS_BT_UUID]) for anywhere/outdoor sync
 * - Discovered Android NSD (_kronis-hub._tcp.)
 * - Mesh-pushed `known_hub_hosts`
 * - Active Wi-Fi / Hotspot gateway auto-probing
 */
object HubDiscovery {
    private const val TAG = "KRONIS_DISC"
    private const val PREFS_NAME = "kronis_hub_discovery"
    private const val KEY_KNOWN_HOSTS = "known_hub_hosts"
    private const val KEY_LAST_ROUTE_LABEL = "last_route_label"
    private const val KEY_LAST_TCP_ENDPOINT = "last_tcp_endpoint"
    private const val KEY_LAST_BT_MAC = "last_bt_mac"
    private const val KEY_LAST_SUCCESS_MS = "last_success_ms"
    private const val KEY_PREFER_BT = "prefer_bt"

    private const val NSD_TYPE = "_kronis-hub._tcp."
    val KRONIS_BT_UUID: UUID = UUID.fromString("8f73c2a0-4b2e-4f7a-9c51-6b42e1121000")

    @Volatile
    private var appContext: Context? = null

    private val nsdStarted = AtomicBoolean(false)
    private val nsdDiscoveredHosts = CopyOnWriteArraySet<String>()

    fun init(context: Context) {
        appContext = context.applicationContext
    }

    fun contextOrNull(): Context? = appContext

    @Synchronized
    fun startNsdDiscovery(context: Context) {
        val appCtx = context.applicationContext
        init(appCtx)
        if (!nsdStarted.compareAndSet(false, true)) return
        try {
            val mgr = appCtx.getSystemService(Context.NSD_SERVICE) as? NsdManager ?: return
            val discoveryListener = object : NsdManager.DiscoveryListener {
                override fun onDiscoveryStarted(regType: String) {
                    Log.d(TAG, "NSD discovery started for $regType")
                }

                override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                    if (!serviceInfo.serviceType.contains("_kronis-hub")) return
                    resolveNsdService(mgr, serviceInfo)
                }

                override fun onServiceLost(serviceInfo: NsdServiceInfo) {}
                override fun onDiscoveryStopped(serviceType: String) {
                    nsdStarted.set(false)
                }

                override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                    nsdStarted.set(false)
                }

                override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {
                    nsdStarted.set(false)
                }
            }
            mgr.discoverServices(NSD_TYPE, NsdManager.PROTOCOL_DNS_SD, discoveryListener)
        } catch (t: Throwable) {
            nsdStarted.set(false)
            Log.w(TAG, "NSD start skipped: ${t.message}")
        }
    }

    @Suppress("DEPRECATION")
    private fun resolveNsdService(mgr: NsdManager, info: NsdServiceInfo) {
        try {
            mgr.resolveService(info, object : NsdManager.ResolveListener {
                override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {}
                override fun onServiceResolved(resolved: NsdServiceInfo) {
                    val host = resolved.host?.hostAddress?.trim() ?: return
                    val port = resolved.port.takeIf { it in 1..65535 } ?: HubConfig.DEFAULT_PORT
                    if (host != "127.0.0.1" && host != "::1") {
                        val endpoint = "$host:$port"
                        nsdDiscoveredHosts.add(endpoint)
                        Log.i(TAG, "NSD discovered Hub endpoint: $endpoint")
                    }
                }
            })
        } catch (_: Throwable) {
        }
    }

    fun hasWifiTransport(context: Context): Boolean {
        return try {
            val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return false
            val net = cm.activeNetwork ?: return false
            val caps = cm.getNetworkCapabilities(net) ?: return false
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) ||
                caps.hasTransport(NetworkCapabilities.TRANSPORT_USB)
        } catch (_: Throwable) {
            false
        }
    }

    fun hasBluetoothConnect(context: Context): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) ==
                PackageManager.PERMISSION_GRANTED
        } else {
            true
        }
    }

    @SuppressLint("MissingPermission")
    fun findBluetoothCompanions(context: Context): List<BluetoothDevice> {
        if (!hasBluetoothConnect(context)) return emptyList()
        val adapter = (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
            ?: BluetoothAdapter.getDefaultAdapter()
            ?: return emptyList()
        if (!adapter.isEnabled) return emptyList()

        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val lastMac = prefs.getString(KEY_LAST_BT_MAC, "") ?: ""

        val bonded = try {
            adapter.bondedDevices?.toList().orEmpty()
        } catch (_: Throwable) {
            emptyList()
        }
        return bonded
            .filter { dev ->
                dev.type != BluetoothDevice.DEVICE_TYPE_LE
            }
            .onEach { dev ->
                // Refresh cached SDP records asynchronously so newly started Phone SPP UUIDs appear.
                try {
                    if (dev.uuids?.any { it.uuid == KRONIS_BT_UUID } != true) {
                        dev.fetchUuidsWithSdp()
                    }
                } catch (_: Throwable) {
                }
            }
            .sortedWith(compareByDescending<BluetoothDevice> {
                it.address == lastMac
            }.thenByDescending { dev ->
                val n = (dev.name ?: "").lowercase()
                n.contains("nothing") || n.contains("phone") || n.contains("pixel") ||
                    n.contains("oneplus") || n.contains("galaxy") || n.contains("a059")
            })
    }

    fun buildTcpCandidates(context: Context?, config: HubConfig): List<Pair<String, Int>> {
        val seen = LinkedHashSet<String>()
        val result = ArrayList<Pair<String, Int>>()

        fun addHostPort(rawHost: String?, port: Int) {
            val h = rawHost?.trim().orEmpty()
            if (h.isEmpty() || h == "0.0.0.0") return
            val key = "$h:$port"
            if (seen.add(key)) {
                result.add(h to port)
            }
        }

        fun addEndpoint(raw: String?) {
            val s = raw?.trim().orEmpty()
            if (s.isEmpty()) return
            val colon = s.lastIndexOf(':')
            if (colon > 0 && colon < s.length - 1 && !s.endsWith("]")) {
                val h = s.substring(0, colon)
                val p = s.substring(colon + 1).toIntOrNull() ?: HubConfig.DEFAULT_PORT
                addHostPort(h, p)
            } else {
                addHostPort(s, config.port)
            }
        }

        if (context != null) {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            addEndpoint(prefs.getString(KEY_LAST_TCP_ENDPOINT, null))
            addHostPort(config.host, config.port)

            // Synced Mesh peer endpoints cached from Hub ACK replies
            val cachedRaw = prefs.getString(KEY_KNOWN_HOSTS, null)
            if (!cachedRaw.isNullOrBlank()) {
                try {
                    val arr = JSONArray(cachedRaw)
                    for (i in 0 until arr.length()) {
                        addEndpoint(arr.optString(i))
                    }
                } catch (_: Throwable) {
                }
            }

            // Live NSD services
            for (ep in nsdDiscoveredHosts) {
                addEndpoint(ep)
            }

            // Active link default gateway (captures Phone hotspot 192.168.43.1 / tether / cafe router)
            for (gw in detectGatewayHosts(context)) {
                addHostPort(gw, config.port)
            }
            addHostPort("192.168.43.1", config.port)
            addHostPort("192.168.137.1", config.port)
        } else {
            addHostPort(config.host, config.port)
        }

        return result
    }

    private fun detectGatewayHosts(context: Context): List<String> {
        val out = ArrayList<String>()
        try {
            val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return out
            val net = cm.activeNetwork ?: return out
            val props = cm.getLinkProperties(net) ?: return out
            for (route in props.routes) {
                val gw = route.gateway
                if (route.isDefaultRoute && gw is Inet4Address) {
                    gw.hostAddress?.let { out.add(it) }
                }
            }
        } catch (_: Throwable) {
        }
        return out
    }

    fun shouldPreferBluetoothFirst(context: Context?): Boolean {
        if (context == null) return false
        if (!hasWifiTransport(context)) return true
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return prefs.getBoolean(KEY_PREFER_BT, false)
    }

    fun recordSuccess(
        context: Context?,
        routeLabel: String,
        tcpEndpoint: String?,
        btMac: String?,
        replyJson: JSONObject?
    ) {
        val ctx = context ?: appContext ?: return
        val prefs = ctx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val ed = prefs.edit()
        ed.putString(KEY_LAST_ROUTE_LABEL, routeLabel)
        ed.putLong(KEY_LAST_SUCCESS_MS, System.currentTimeMillis())
        if (!tcpEndpoint.isNullOrBlank()) {
            ed.putString(KEY_LAST_TCP_ENDPOINT, tcpEndpoint)
            ed.putBoolean(KEY_PREFER_BT, false)
        }
        if (!btMac.isNullOrBlank()) {
            ed.putString(KEY_LAST_BT_MAC, btMac)
            ed.putBoolean(KEY_PREFER_BT, true)
        }
        val knownArr = replyJson?.optJSONArray("known_hub_hosts")
        if (knownArr != null && knownArr.length() > 0) {
            ed.putString(KEY_KNOWN_HOSTS, knownArr.toString())
        }
        ed.apply()
    }

    fun lastRouteLabel(context: Context): String {
        return context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getString(KEY_LAST_ROUTE_LABEL, "Auto-discovering") ?: "Auto-discovering"
    }

    fun lastSuccessMs(context: Context): Long {
        return context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getLong(KEY_LAST_SUCCESS_MS, 0L)
    }

    fun describeAutoSummary(context: Context, cfg: HubConfig): String {
        val btCount = findBluetoothCompanions(context).size
        val nsdCount = nsdDiscoveredHosts.size
        val tcpCount = buildTcpCandidates(context, cfg).size
        return "BT paired: $btCount · NSD: $nsdCount · Candidates: $tcpCount"
    }
}
