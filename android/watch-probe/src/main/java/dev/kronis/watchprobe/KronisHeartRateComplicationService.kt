package dev.kronis.watchprobe

import android.app.PendingIntent
import android.content.Intent
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationRequest

/**
 * Provides debounced, non-flickering heart rate (last valid BPM > 0) for the 9 o'clock subdial.
 */
class KronisHeartRateComplicationService : ComplicationDataSourceService() {

    override fun onComplicationRequest(
        request: ComplicationRequest,
        listener: ComplicationRequestListener
    ) {
        WatchFaceState.loadFreshAsync(applicationContext) { snap ->
            val hrTxt = if (snap.hrBpm > 0.0) "${snap.hrBpm.toInt()}" else "--"
            val tapIntent = Intent(applicationContext, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            }
            val tapAction = PendingIntent.getActivity(
                applicationContext,
                2000 + request.complicationInstanceId,
                tapIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val data: ComplicationData? = when (request.complicationType) {
                ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(
                    text = PlainComplicationText.Builder(hrTxt).build(),
                    contentDescription = PlainComplicationText.Builder("Heart Rate $hrTxt BPM").build()
                )
                    .setTitle(PlainComplicationText.Builder("BPM").build())
                    .setTapAction(tapAction)
                    .build()

                else -> null
            }
            listener.onComplicationData(data)
        }
    }

    override fun getPreviewData(type: ComplicationType): ComplicationData? {
        return when (type) {
            ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(
                text = PlainComplicationText.Builder("76").build(),
                contentDescription = PlainComplicationText.Builder("Heart Rate 76 BPM").build()
            )
                .setTitle(PlainComplicationText.Builder("BPM").build())
                .build()

            else -> null
        }
    }
}
