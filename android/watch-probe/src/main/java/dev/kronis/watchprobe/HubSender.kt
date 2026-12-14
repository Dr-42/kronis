package dev.kronis.watchprobe

import android.os.Build
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets

object HubSender {
    private const val TAG = "KRONIS_SENDER"
    private const val CONNECT_TIMEOUT_MS = 4_000
    private const val READ_TIMEOUT_MS = 5_000
    private const val MAX_PAYLOAD_BYTES = 67_108_864 // 64 MiB ceiling matching kronis-telemetry-hub

    data class SendAck(
        val ok: Boolean,
        val alertJson: JSONObject? = null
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

    fun sendEventsWithAck(config: HubConfig, events: List<JSONObject>): SendAck {
        if (events.isEmpty()) return SendAck(ok = true)
        val json = buildSchema2Envelope(config, events)
        return sendFramedJsonWithAck(config, json)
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
        targetNodeId: String? = null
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
        return sendEventsWithAck(config, listOf(ev))
    }

    fun sendFramedJson(config: HubConfig, json: String): Boolean {
        return sendFramedJsonWithAck(config, json).ok
    }

    fun sendFramedJsonWithAck(config: HubConfig, json: String): SendAck {
        val payloadBytes = json.toByteArray(StandardCharsets.UTF_8)
        if (payloadBytes.isEmpty() || payloadBytes.size > MAX_PAYLOAD_BYTES) {
            Log.e(TAG, "Invalid payload size: ${payloadBytes.size}")
            return SendAck(ok = false)
        }

        val frameHeader = ByteBuffer.allocate(4)
            .order(ByteOrder.BIG_ENDIAN)
            .putInt(payloadBytes.size)
            .array()

        var socket: Socket? = null
        return try {
            socket = Socket()
            socket.tcpNoDelay = true
            socket.soTimeout = READ_TIMEOUT_MS
            socket.connect(InetSocketAddress(config.host, config.port), CONNECT_TIMEOUT_MS)

            val out = socket.getOutputStream()
            out.write(frameHeader)
            out.write(payloadBytes)
            out.flush()
            socket.shutdownOutput()

            val ack = readAck(BufferedInputStream(socket.getInputStream())).trim()
            val ok = ack.startsWith("ok", ignoreCase = true)
            if (!ok) {
                Log.w(TAG, "Hub ack rejected: '$ack'")
                return SendAck(ok = false)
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
            SendAck(ok = true, alertJson = alertObj)
        } catch (e: Exception) {
            Log.w(TAG, "Send failed to ${config.host}:${config.port}: ${e.message}")
            SendAck(ok = false)
        } finally {
            try {
                socket?.close()
            } catch (_: Exception) {
            }
        }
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
