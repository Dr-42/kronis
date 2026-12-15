package dev.kronis.watchprobe

import android.annotation.SuppressLint
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.os.Build
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets

object HubSender {
    private const val TAG = "KRONIS_SENDER"
    private const val TCP_CONNECT_TIMEOUT_MS = 1_500
    private const val READ_TIMEOUT_MS = 5_000
    private const val MAX_PAYLOAD_BYTES = 67_108_864 // 64 MiB ceiling matching kronis-telemetry-hub

    @Volatile
    private var appContext: Context? = null

    fun init(context: Context) {
        val appCtx = context.applicationContext
        appContext = appCtx
        HubDiscovery.init(appCtx)
    }

    data class SendAck(
        val ok: Boolean,
        val alertJson: JSONObject? = null,
        val routeLabel: String = ""
    )

    fun buildSchema2Envelope(config: HubConfig, events: List<JSONObject>): String {
        val eventsArr = JSONArray()
        for (ev in events) {
            eventsArr.put(ev)
        }
        val root = JSONObject()
        root.put("schema", HubConfig.SCHEMA_VERSION)
        root.put("owner_id", config.ownerId)
        root.put("device_id", config.deviceId)
        root.put("device_model", Build.MODEL ?: "OPWWE234")
        root.put("sent_at_ms", System.currentTimeMillis())
        root.put("events", eventsArr)
        return root.toString()
    }

    fun sendEvents(config: HubConfig, events: List<JSONObject>): Boolean {
        return sendEventsWithAck(config, events).ok
    }

    fun sendEventsWithAck(
        config: HubConfig,
        events: List<JSONObject>,
        context: Context? = null
    ): SendAck {
        if (events.isEmpty()) return SendAck(ok = true)
        val json = buildSchema2Envelope(config, events)
        return sendFramedJsonWithAck(config, json, context)
    }

    fun sendMicroLabel(
        config: HubConfig,
        label: String,
        context: String,
        isNegative: Boolean,
        targetNodeId: String? = null
    ): Boolean {
        return sendMicroLabelWithAck(config, label, context, isNegative, targetNodeId).ok
    }

    fun sendMicroLabelWithAck(
        config: HubConfig,
        label: String,
        context: String,
        isNegative: Boolean,
        targetNodeId: String? = null,
        appCtx: Context? = null
    ): SendAck {
        val ev = JSONObject().apply {
            put("ts_ms", System.currentTimeMillis())
            put("kind", "micro_label")
            put("label", label)
            put("context", context)
            put("is_negative", isNegative)
            if (targetNodeId != null) {
                put("target_node_id", targetNodeId)
            }
        }
        return sendEventsWithAck(config, listOf(ev), appCtx)
    }

    fun sendFramedJson(config: HubConfig, json: String): Boolean {
        return sendFramedJsonWithAck(config, json).ok
    }

    fun sendFramedJsonWithAck(
        config: HubConfig,
        json: String,
        context: Context? = null
    ): SendAck {
        val ctx = context?.applicationContext ?: appContext ?: HubDiscovery.contextOrNull()
        val payloadBytes = json.toByteArray(StandardCharsets.UTF_8)
        if (payloadBytes.isEmpty() || payloadBytes.size > MAX_PAYLOAD_BYTES) {
            Log.e(TAG, "Invalid payload size: ${payloadBytes.size}")
            return SendAck(ok = false)
        }

        val frameHeader = ByteBuffer.allocate(4)
            .order(ByteOrder.BIG_ENDIAN)
            .putInt(payloadBytes.size)
            .array()

        val btFirst = HubDiscovery.shouldPreferBluetoothFirst(ctx)
        if (btFirst && ctx != null) {
            tryBluetoothCompanions(ctx, frameHeader, payloadBytes)?.let { return it }
            tryTcpCandidates(ctx, config, frameHeader, payloadBytes)?.let { return it }
        } else {
            tryTcpCandidates(ctx, config, frameHeader, payloadBytes)?.let { return it }
            if (ctx != null) {
                tryBluetoothCompanions(ctx, frameHeader, payloadBytes)?.let { return it }
            }
        }

        return SendAck(ok = false)
    }

    private fun tryTcpCandidates(
        ctx: Context?,
        config: HubConfig,
        frameHeader: ByteArray,
        payloadBytes: ByteArray
    ): SendAck? {
        if (ctx != null && !HubDiscovery.hasWifiTransport(ctx)) {
            return null
        }
        val candidates = HubDiscovery.buildTcpCandidates(ctx, config)
        for ((host, port) in candidates) {
            var socket: Socket? = null
            try {
                socket = Socket()
                socket.tcpNoDelay = true
                socket.soTimeout = READ_TIMEOUT_MS
                socket.connect(InetSocketAddress(host, port), TCP_CONNECT_TIMEOUT_MS)

                val out = socket.getOutputStream()
                out.write(frameHeader)
                out.write(payloadBytes)
                out.flush()
                socket.shutdownOutput()

                val ack = readAck(BufferedInputStream(socket.getInputStream())).trim()
                val parsed = parseAckString(ack, "Wi-Fi · $host")
                if (parsed != null) {
                    HubDiscovery.recordSuccess(
                        ctx,
                        routeLabel = parsed.routeLabel,
                        tcpEndpoint = "$host:$port",
                        btMac = null,
                        replyJson = parsed.alertJson
                    )
                    return parsed
                }
            } catch (e: Exception) {
                Log.d(TAG, "TCP probe skipped $host:$port (${e.message})")
            } finally {
                try {
                    socket?.close()
                } catch (_: Exception) {
                }
            }
        }
        return null
    }

    @SuppressLint("MissingPermission")
    private fun tryBluetoothCompanions(
        ctx: Context,
        frameHeader: ByteArray,
        payloadBytes: ByteArray
    ): SendAck? {
        val companions = HubDiscovery.findBluetoothCompanions(ctx)
        for (dev in companions) {
            var sock: BluetoothSocket? = null
            try {
                sock = dev.createRfcommSocketToServiceRecord(HubDiscovery.KRONIS_BT_UUID)
                sock.connect()

                val out = DataOutputStream(sock.outputStream)
                out.write(frameHeader)
                out.write(payloadBytes)
                out.flush()

                val input = DataInputStream(BufferedInputStream(sock.inputStream))
                val replyLen = input.readInt()
                if (replyLen <= 0 || replyLen > 262_144) {
                    continue
                }
                val replyBytes = ByteArray(replyLen)
                input.readFully(replyBytes)
                val ack = String(replyBytes, StandardCharsets.UTF_8).trim()
                val devName = dev.name?.trim()?.ifEmpty { "Phone" } ?: "Phone"
                val parsed = parseAckString(ack, "BT · $devName")
                if (parsed != null) {
                    HubDiscovery.recordSuccess(
                        ctx,
                        routeLabel = parsed.routeLabel,
                        tcpEndpoint = null,
                        btMac = dev.address,
                        replyJson = parsed.alertJson
                    )
                    return parsed
                }
            } catch (e: Exception) {
                Log.d(TAG, "BT companion skipped ${dev.address}: ${e.message}")
            } finally {
                try {
                    sock?.close()
                } catch (_: Exception) {
                }
            }
        }
        return null
    }

    private fun parseAckString(ack: String, routeLabel: String): SendAck? {
        val ok = ack.startsWith("ok", ignoreCase = true)
        if (!ok) {
            Log.w(TAG, "Hub ack rejected on $routeLabel: '$ack'")
            return null
        }
        var alertObj: JSONObject? = null
        val braceIdx = ack.indexOf('{')
        if (braceIdx >= 0) {
            alertObj = try {
                JSONObject(ack.substring(braceIdx))
            } catch (_: Exception) {
                null
            }
        }
        return SendAck(ok = true, alertJson = alertObj, routeLabel = routeLabel)
    }

    private fun readAck(input: BufferedInputStream): String {
        val baos = ByteArrayOutputStream()
        val buf = ByteArray(1024)
        var read: Int
        while (input.read(buf).also { read = it } != -1) {
            baos.write(buf, 0, read)
            if (baos.size() >= 131_072) break
        }
        return baos.toString(StandardCharsets.UTF_8.name())
    }
}
