package dev.kronis.watchprobe

import android.app.Activity
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.hardware.Sensor
import android.hardware.SensorManager
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.widget.ScrollView
import android.widget.TextView

class ProbeActivity : Activity() {

    companion object {
        private const val TAG = "KRONIS_PROBE"
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val sm = getSystemService(Context.SENSOR_SERVICE) as SensorManager
        val sensors = sm.getSensorList(Sensor.TYPE_ALL)

        val sb = StringBuilder()
        val header = "KRONIS SENSOR PROBE | model=${Build.MODEL} | sdk=${Build.VERSION.SDK_INT} | total=${sensors.size}"
        sb.appendLine(header)
        sb.appendLine("=".repeat(64))
        Log.i(TAG, header)

        sensors.forEachIndexed { idx, s ->
            val line = String.format(
                "[%02d] type=%d (%s) | name=%s | vendor=%s | minDelayUs=%d | maxDelayUs=%d | fifoMax=%d | power=%.3fmA | res=%.5f | maxRange=%.3f",
                idx + 1,
                s.type,
                s.stringType ?: "unknown",
                s.name,
                s.vendor,
                s.minDelay,
                s.maxDelay,
                s.fifoMaxEventCount,
                s.power,
                s.resolution,
                s.maximumRange
            )
            Log.i(TAG, line)
            sb.appendLine(line)
        }

        val textView = TextView(this).apply {
            text = sb.toString()
            typeface = Typeface.MONOSPACE
            textSize = 10f
            setTextColor(Color.parseColor("#E2E2EA"))
            setBackgroundColor(Color.parseColor("#0A0A0C"))
            setPadding(24, 32, 24, 48)
        }

        val scroll = ScrollView(this).apply {
            setBackgroundColor(Color.parseColor("#0A0A0C"))
            addView(textView)
        }
        setContentView(scroll)
    }
}
