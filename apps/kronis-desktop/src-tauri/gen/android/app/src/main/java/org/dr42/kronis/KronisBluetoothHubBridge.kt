package org.dr42.kronis

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothServerSocket
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.content.pm.PackageManager
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.util.Log
import androidx.core.content.ContextCompat
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Zero-config Watch-to-Phone transport bridge:
 * 1. Accepts bonded Wear OS RFCOMM SPP frames on [SERVICE_UUID] and proxies them
 *    to localhost 127.0.0.1:11210 (Phone's native Kronis Telemetry Hub). Works even when
 *    both devices are away from home Wi-Fi or outdoors on cellular.
 * 2. Registers Android NSD (_kronis-hub._tcp. port 11210) so local/hotspot Wi-Fi probes
 *    find this Hub automatically without typing IPs on the watch.
 */
class KronisBluetoothHubBridge(private val context: Context) {

    companion object {
        private const val TAG = "KRONIS_BT_HUB"
        private const val SERVICE_NAME = "KronisCompanionHub"
        val SERVICE_UUID: UUID = UUID.fromString("8f73c2a0-4b2e-4f7a-9c51-6b42e1121000")
        private const val LOCAL_HUB_PORT = 11210
        private const val MAX_FRAME_BYTES = 16 * 1024 * 1024
        private const val NSD_TYPE = "_kronis-hub._tcp."
        private const val NSD_NAME = "KronisPhoneHub"
    }

    private val running = AtomicBoolean(false)
    private val btExecutor = Executors.newCachedThreadPool()

    @Volatile
    private var acceptThread: Thread? = null

    @Volatile
    private var serverSocket: BluetoothServerSocket? = null

    private var nsdManager: NsdManager? = null
    private var nsdListener: NsdManager.RegistrationListener? = null

    fun start() {
        if (!running.compareAndSet(false, true)) return
        registerNsdService()
        val t = Thread({ acceptLoop() }, "kronis-bt-hub-accept")
        t.isDaemon = true
        acceptThread = t
        t.start()
    }

    fun stop() {
        if (!running.compareAndSet(true, false)) return
        try {
            serverSocket?.close()
        } catch (_: Throwable) {
        }
        serverSocket = null
        acceptThread?.interrupt()
        acceptThread = null
        unregisterNsdService()
        btExecutor.shutdownNow()
    }

    private fun hasBluetoothConnect(): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_CONNECT) ==
                PackageManager.PERMISSION_GRANTED
        } else {
            true
        }
    }

    @SuppressLint("MissingPermission")
    private fun acceptLoop() {
        val btManager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
        val adapter = btManager?.adapter
        if (adapter == null) {
            Log.i(TAG, "Bluetooth adapter unavailable")
            return
        }

        while (running.get()) {
            if (!adapter.isEnabled || !hasBluetoothConnect()) {
                try {
                    Thread.sleep(6_000L)
                } catch (_: InterruptedException) {
                    return
                }
                continue
            }

            var srv: BluetoothServerSocket? = null
            try {
                srv = adapter.listenUsingRfcommWithServiceRecord(SERVICE_NAME, SERVICE_UUID)
                serverSocket = srv
                Log.i(TAG, "RFCOMM companion hub listening for watch connections")
                while (running.get() && adapter.isEnabled) {
                    val sock = srv.accept() ?: break
                    @SuppressLint("MissingPermission")
                    val isBonded = sock.remoteDevice?.bondState == android.bluetooth.BluetoothDevice.BOND_BONDED
                    if (!isBonded) {
                        Log.w(TAG, "Rejected unbonded BT client: ${sock.remoteDevice?.address}")
                        try {
                            sock.close()
                        } catch (_: Throwable) {
                        }
                        continue
                    }
                    btExecutor.execute { handleWatchClient(sock) }
                }
            } catch (t: Throwable) {
                if (running.get()) {
                    Log.w(TAG, "RFCOMM listen/accept cycle ended: ${t.message}")
                }
                try {
                    Thread.sleep(4_000L)
                } catch (_: InterruptedException) {
                    return
                }
            } finally {
                try {
                    srv?.close()
                } catch (_: Throwable) {
                }
                if (serverSocket === srv) {
                    serverSocket = null
                }
            }
        }
    }

    private fun handleWatchClient(sock: BluetoothSocket) {
        try {
            val input = DataInputStream(BufferedInputStream(sock.inputStream))
            val output = DataOutputStream(sock.outputStream)
            while (running.get()) {
                val len = try {
                    input.readInt()
                } catch (_: Throwable) {
                    break
                }
                if (len <= 0 || len > MAX_FRAME_BYTES) {
                    val errBytes = "error: bad length".toByteArray(StandardCharsets.UTF_8)
                    output.writeInt(errBytes.size)
                    output.write(errBytes)
                    output.flush()
                    break
                }
                val payload = ByteArray(len)
                input.readFully(payload)

                val replyBytes = forwardToLocalHub(payload)
                output.writeInt(replyBytes.size)
                output.write(replyBytes)
                output.flush()
            }
        } catch (t: Throwable) {
            Log.d(TAG, "Watch BT session closed: ${t.message}")
        } finally {
            try {
                sock.close()
            } catch (_: Throwable) {
            }
        }
    }

    private fun forwardToLocalHub(payloadBytes: ByteArray): ByteArray {
        var tcp: Socket? = null
        return try {
            tcp = Socket()
            tcp.tcpNoDelay = true
            tcp.soTimeout = 5_000
            tcp.connect(InetSocketAddress("127.0.0.1", LOCAL_HUB_PORT), 2_000)

            val hdr = ByteBuffer.allocate(4)
                .order(ByteOrder.BIG_ENDIAN)
                .putInt(payloadBytes.size)
                .array()
            val out = tcp.getOutputStream()
            out.write(hdr)
            out.write(payloadBytes)
            out.flush()
            tcp.shutdownOutput()

            val buf = ByteArray(1024)
            val baos = ByteArrayOutputStream()
            val stream = BufferedInputStream(tcp.getInputStream())
            var read: Int
            while (stream.read(buf).also { read = it } != -1) {
                baos.write(buf, 0, read)
                if (baos.size() >= 262_144) break
            }
            val bytes = baos.toByteArray()
            if (bytes.isEmpty()) "error: empty hub reply".toByteArray(StandardCharsets.UTF_8) else bytes
        } catch (t: Throwable) {
            "error: phone hub unreachable (${t.message})".toByteArray(StandardCharsets.UTF_8)
        } finally {
            try {
                tcp?.close()
            } catch (_: Throwable) {
            }
        }
    }

    private fun registerNsdService() {
        try {
            val mgr = context.getSystemService(Context.NSD_SERVICE) as? NsdManager ?: return
            val info = NsdServiceInfo().apply {
                serviceName = NSD_NAME
                serviceType = NSD_TYPE
                port = LOCAL_HUB_PORT
            }
            val listener = object : NsdManager.RegistrationListener {
                override fun onServiceRegistered(nsdServiceInfo: NsdServiceInfo) {
                    Log.i(TAG, "NSD registered: ${nsdServiceInfo.serviceName}")
                }
                override fun onRegistrationFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {
                    Log.w(TAG, "NSD registration failed: $errorCode")
                }
                override fun onServiceUnregistered(arg0: NsdServiceInfo) {}
                override fun onUnregistrationFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {}
            }
            nsdManager = mgr
            nsdListener = listener
            mgr.registerService(info, NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (t: Throwable) {
            Log.w(TAG, "NSD unavailable: ${t.message}")
        }
    }

    private fun unregisterNsdService() {
        try {
            val mgr = nsdManager
            val listener = nsdListener
            if (mgr != null && listener != null) {
                mgr.unregisterService(listener)
            }
        } catch (_: Throwable) {
        }
        nsdManager = null
        nsdListener = null
    }
}
