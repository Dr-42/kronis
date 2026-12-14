package org.dr42.kronis

import android.content.Context
import android.content.pm.PackageManager
import android.health.connect.HealthConnectException
import android.health.connect.HealthConnectManager
import android.health.connect.ReadRecordsRequestUsingFilters
import android.health.connect.ReadRecordsResponse
import android.health.connect.TimeInstantRangeFilter
import android.health.connect.datatypes.HeartRateRecord
import android.health.connect.datatypes.Record
import android.health.connect.datatypes.SleepSessionRecord
import android.os.Build
import android.os.OutcomeReceiver
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.time.Instant
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * Passively reads SleepSessionRecord and HeartRateRecord written by OHealth / Watch into
 * Android Health Connect (API 34+) and submits them to Kronis's local Telemetry Hub (:11210)
 * so CRDT replication spreads watch sleep & HR to all devices with zero extra watch battery drain.
 */
object HealthConnectSync {
    private const val TAG = "KRONIS_HC"
    private const val PREFS_NAME = "kronis_hc_sync"
    private const val KEY_LAST_SLEEP_MS = "last_sleep_sync_ms"
    private const val KEY_LAST_HR_MS = "last_hr_sync_ms"
    private const val LOOKBACK_INITIAL_MS = 29L * 24L * 3_600_000L
    private const val OVERLAP_GRACE_MS = 60_000L
    private const val MAX_BATCH = 1_500

    private val queryExecutor = Executors.newSingleThreadExecutor()

    fun hasAnyPermission(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < 34) return false
        return hasPerm(context, "android.permission.health.READ_SLEEP") ||
            hasPerm(context, "android.permission.health.READ_HEART_RATE")
    }

    private fun hasPerm(context: Context, perm: String): Boolean {
        return ContextCompat.checkSelfPermission(context, perm) == PackageManager.PERMISSION_GRANTED
    }

    fun syncIfPermitted(context: Context): Int {
        if (Build.VERSION.SDK_INT < 34) return 0
        if (!hasAnyPermission(context)) return 0
        return syncApi34(context.applicationContext)
    }

    @RequiresApi(34)
    private fun syncApi34(context: Context): Int {
        val hc = context.getSystemService(HealthConnectManager::class.java) ?: return 0
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val nowMs = System.currentTimeMillis()
        val events = ArrayList<JSONObject>()

        var sleepReadCount = 0
        var maxSleepEndMs = prefs.getLong(KEY_LAST_SLEEP_MS, 0L)
        if (hasPerm(context, "android.permission.health.READ_SLEEP")) {
            val sinceSleep = if (maxSleepEndMs > 0L) {
                maxOf(0L, maxSleepEndMs - OVERLAP_GRACE_MS)
            } else {
                nowMs - LOOKBACK_INITIAL_MS
            }
            val sleepRecs = readRecordsRange(hc, SleepSessionRecord::class.java, sinceSleep, nowMs)
            sleepReadCount = sleepRecs.size
            for (rec in sleepRecs) {
                val startMs = rec.startTime.toEpochMilli()
                val endMs = rec.endTime.toEpochMilli()
                if (endMs <= startMs || endMs - startMs < 900_000L) continue
                val origin = rec.metadata.dataOrigin.packageName
                val title = rec.title?.toString()?.trim()?.ifEmpty { null } ?: "Sleep"
                events.add(
                    JSONObject().apply {
                        put("ts_ms", endMs)
                        put("kind", "sleep_session")
                        put("start_ms", startMs)
                        put("end_ms", endMs)
                        put("title", title)
                        put("source", "$origin:health_connect")
                    }
                )
                if (endMs > maxSleepEndMs) maxSleepEndMs = endMs
            }
        }

        var hrReadCount = 0
        var maxHrMs = prefs.getLong(KEY_LAST_HR_MS, 0L)
        if (hasPerm(context, "android.permission.health.READ_HEART_RATE")) {
            val sinceHr = if (maxHrMs > 0L) {
                maxHrMs + 1L
            } else {
                nowMs - LOOKBACK_INITIAL_MS
            }
            val hrRecs = readRecordsRange(hc, HeartRateRecord::class.java, sinceHr, nowMs)
            hrReadCount = hrRecs.size
            for (rec in hrRecs) {
                for (sample in rec.samples) {
                    val ts = sample.time.toEpochMilli()
                    val bpm = sample.beatsPerMinute.toDouble()
                    if (ts < sinceHr || bpm !in 30.0..230.0) continue
                    events.add(
                        JSONObject().apply {
                            put("ts_ms", ts)
                            put("kind", "heart_rate")
                            put("value", bpm)
                        }
                    )
                    if (ts > maxHrMs) maxHrMs = ts
                }
            }
        }

        Log.i(TAG, "Scanned HealthConnect: sleepRecs=$sleepReadCount hrRecs=$hrReadCount events=${events.size}")
        if (events.isEmpty()) return 0

        val owner = readConfiguredOwner(context)
        var sentCount = 0
        var idx = 0
        while (idx < events.size) {
            val endIdx = minOf(idx + MAX_BATCH, events.size)
            val slice = events.subList(idx, endIdx)
            if (!postSchema2ToLocalHub(owner, slice)) {
                Log.w(TAG, "Failed posting ${slice.size} Health Connect events to local hub")
                break
            }
            sentCount += slice.size
            idx = endIdx
        }

        if (sentCount > 0) {
            prefs.edit()
                .putLong(KEY_LAST_SLEEP_MS, maxSleepEndMs)
                .putLong(KEY_LAST_HR_MS, maxHrMs)
                .apply()
            Log.i(TAG, "Synced $sentCount Health Connect events (sleep + HR) into Kronis Hub")
        }
        return sentCount
    }

    @RequiresApi(34)
    private fun <T : Record> readRecordsRange(
        hc: HealthConnectManager,
        cls: Class<T>,
        startMs: Long,
        endMs: Long
    ): List<T> {
        val out = ArrayList<T>()
        if (endMs <= startMs) return out
        val filter = TimeInstantRangeFilter.Builder()
            .setStartTime(Instant.ofEpochMilli(startMs))
            .setEndTime(Instant.ofEpochMilli(endMs))
            .build()

        var pageToken: Long? = null
        for (page in 0 until 100) {
            val builder = ReadRecordsRequestUsingFilters.Builder(cls)
                .setTimeRangeFilter(filter)
                .setPageSize(500)
            if (pageToken != null) {
                builder.setPageToken(pageToken)
            } else {
                builder.setAscending(true)
            }
            val latch = CountDownLatch(1)
            var response: ReadRecordsResponse<T>? = null
            hc.readRecords(
                builder.build(),
                queryExecutor,
                object : OutcomeReceiver<ReadRecordsResponse<T>, HealthConnectException> {
                    override fun onResult(result: ReadRecordsResponse<T>) {
                        response = result
                        latch.countDown()
                    }

                    override fun onError(error: HealthConnectException) {
                        Log.w(TAG, "readRecords(${cls.simpleName}) error: ${error.message}")
                        latch.countDown()
                    }
                }
            )
            if (!latch.await(10, TimeUnit.SECONDS)) break
            val resp = response ?: break
            out.addAll(resp.records)
            val next = resp.nextPageToken
            if (next <= 0L || resp.records.isEmpty()) break
            pageToken = next
        }
        return out
    }

    private fun readConfiguredOwner(context: Context): String {
        return try {
            val file = File(context.applicationInfo.dataDir, "settings.json")
            if (!file.exists()) return "dr42"
            val root = JSONObject(file.readText())
            root.optString("owner", "dr42").ifBlank { "dr42" }
        } catch (_: Exception) {
            "dr42"
        }
    }

    private fun postSchema2ToLocalHub(owner: String, events: List<JSONObject>): Boolean {
        val eventsArr = JSONArray()
        for (ev in events) eventsArr.put(ev)
        val root = JSONObject().apply {
            put("schema", 2)
            put("owner_id", owner)
            put("device_id", "ohealth-healthconnect")
            put("device_model", Build.MODEL ?: "Android")
            put("sent_at_ms", System.currentTimeMillis())
            put("events", eventsArr)
        }
        val payload = root.toString().toByteArray(StandardCharsets.UTF_8)
        val hdr = ByteBuffer.allocate(4).order(ByteOrder.BIG_ENDIAN).putInt(payload.size).array()
        var sock: Socket? = null
        return try {
            sock = Socket()
            sock.tcpNoDelay = true
            sock.soTimeout = 4_000
            sock.connect(InetSocketAddress("127.0.0.1", 11210), 2_000)
            val out = sock.getOutputStream()
            out.write(hdr)
            out.write(payload)
            out.flush()
            sock.shutdownOutput()
            val bis = BufferedInputStream(sock.getInputStream())
            val baos = ByteArrayOutputStream()
            val buf = ByteArray(512)
            var r: Int
            while (bis.read(buf).also { r = it } != -1) {
                baos.write(buf, 0, r)
                if (baos.size() >= 16_384) break
            }
            baos.toString(StandardCharsets.UTF_8.name()).trim().startsWith("ok", ignoreCase = true)
        } catch (e: Exception) {
            Log.w(TAG, "postSchema2ToLocalHub error: ${e.message}")
            false
        } finally {
            try {
                sock?.close()
            } catch (_: Exception) {
            }
        }
    }
}
