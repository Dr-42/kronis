package dev.kronis.watchprobe

import android.content.Context
import android.util.Log
import org.json.JSONObject
import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.nio.charset.StandardCharsets

/**
 * Append-only local JSONL ring buffer for watch sensor logs.
 *
 * Sensor bursts append passively to disk; periodic sync cycles read batches,
 * stream them to the active Hub/Phone endpoint, and truncate sent entries on ACK.
 */
class TelemetryLogBuffer(context: Context) {

    companion object {
        private const val TAG = "KRONIS_LOGBUF"
        private const val FILE_NAME = "kronis_telemetry.jsonl"
        private const val TEMP_FILE_NAME = "kronis_telemetry.jsonl.tmp"
        private const val MAX_LOG_BYTES = 4L * 1024L * 1024L // 4 MiB offline cap
    }

    data class BatchSlice(
        val events: List<JSONObject>,
        val linesRead: Int
    )

    private val lock = Any()
    private val logFile = File(context.filesDir, FILE_NAME)
    private val tempFile = File(context.filesDir, TEMP_FILE_NAME)

    fun appendEvents(events: List<JSONObject>) {
        if (events.isEmpty()) return
        synchronized(lock) {
            try {
                if (logFile.exists() && logFile.length() >= MAX_LOG_BYTES) {
                    trimOldestHalfLocked()
                }
                BufferedWriter(
                    OutputStreamWriter(FileOutputStream(logFile, true), StandardCharsets.UTF_8)
                ).use { writer ->
                    for (ev in events) {
                        writer.write(ev.toString())
                        writer.newLine()
                    }
                }
            } catch (e: Exception) {
                Log.w(TAG, "Failed appending ${events.size} events: ${e.message}")
            }
        }
    }

    fun readHeadBatch(maxLines: Int): BatchSlice {
        synchronized(lock) {
            if (!logFile.exists() || logFile.length() == 0L) {
                return BatchSlice(emptyList(), 0)
            }
            val parsed = ArrayList<JSONObject>(minOf(maxLines, 256))
            var linesRead = 0
            try {
                BufferedReader(
                    InputStreamReader(FileInputStream(logFile), StandardCharsets.UTF_8)
                ).use { reader ->
                    while (linesRead < maxLines) {
                        val line = reader.readLine() ?: break
                        linesRead += 1
                        val trimmed = line.trim()
                        if (trimmed.isEmpty()) continue
                        try {
                            parsed.add(JSONObject(trimmed))
                        } catch (_: Exception) {
                            // Skip partial/corrupt line and keep advancing offset
                        }
                    }
                }
            } catch (e: Exception) {
                Log.w(TAG, "Failed reading batch: ${e.message}")
                return BatchSlice(emptyList(), 0)
            }
            return BatchSlice(parsed, linesRead)
        }
    }

    /**
     * Drops [linesConsumed] lines from the front of the log; truncates to empty when drained.
     */
    fun consumeHeadLines(linesConsumed: Int) {
        if (linesConsumed <= 0) return
        synchronized(lock) {
            if (!logFile.exists() || logFile.length() == 0L) return
            try {
                var remainingLines = 0
                BufferedReader(
                    InputStreamReader(FileInputStream(logFile), StandardCharsets.UTF_8)
                ).use { reader ->
                    var skipped = 0
                    while (skipped < linesConsumed) {
                        if (reader.readLine() == null) break
                        skipped += 1
                    }
                    val firstTailLine = reader.readLine()
                    if (firstTailLine == null) {
                        resetLocked()
                        return
                    }
                    BufferedWriter(
                        OutputStreamWriter(FileOutputStream(tempFile, false), StandardCharsets.UTF_8)
                    ).use { writer ->
                        writer.write(firstTailLine)
                        writer.newLine()
                        remainingLines += 1
                        while (true) {
                            val line = reader.readLine() ?: break
                            writer.write(line)
                            writer.newLine()
                            remainingLines += 1
                        }
                    }
                }
                if (remainingLines == 0) {
                    tempFile.delete()
                    resetLocked()
                } else if (!tempFile.renameTo(logFile)) {
                    logFile.delete()
                    tempFile.renameTo(logFile)
                }
            } catch (e: Exception) {
                Log.w(TAG, "Failed consuming $linesConsumed lines: ${e.message}")
                tempFile.delete()
            }
            Unit
        }
    }

    fun reset() {
        synchronized(lock) {
            resetLocked()
        }
    }

    fun sizeBytes(): Long {
        synchronized(lock) {
            return if (logFile.exists()) logFile.length() else 0L
        }
    }

    private fun resetLocked() {
        try {
            FileOutputStream(logFile, false).close()
        } catch (_: Exception) {
            logFile.delete()
        }
    }

    private fun trimOldestHalfLocked() {
        val targetBytes = MAX_LOG_BYTES / 2L
        val length = logFile.length()
        if (length <= targetBytes) return
        try {
            FileInputStream(logFile).use { fis ->
                val skipBytes = length - targetBytes
                var skipped = 0L
                while (skipped < skipBytes) {
                    val step = fis.skip(skipBytes - skipped)
                    if (step <= 0L) break
                    skipped += step
                }
                BufferedReader(InputStreamReader(fis, StandardCharsets.UTF_8)).use { reader ->
                    // Discard partial first line after byte seek
                    reader.readLine()
                    BufferedWriter(
                        OutputStreamWriter(FileOutputStream(tempFile, false), StandardCharsets.UTF_8)
                    ).use { writer ->
                        while (true) {
                            val line = reader.readLine() ?: break
                            writer.write(line)
                            writer.newLine()
                        }
                    }
                }
            }
            if (!tempFile.renameTo(logFile)) {
                logFile.delete()
                tempFile.renameTo(logFile)
            }
        } catch (e: Exception) {
            Log.w(TAG, "Trim oldest half failed: ${e.message}")
            tempFile.delete()
            resetLocked()
        }
    }
}
