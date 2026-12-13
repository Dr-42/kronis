package dev.kronis.watchprobe

import android.app.PendingIntent
import android.content.Intent
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.RangedValueComplicationData
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationRequest
import java.util.Locale
import kotlin.math.roundToInt

class KronisFitnessComplicationService : ComplicationDataSourceService() {

    override fun onComplicationRequest(
        request: ComplicationRequest,
        listener: ComplicationRequestListener
    ) {
        WatchFaceState.loadFreshAsync(applicationContext) { snap ->
            val kcalShort = when {
                snap.dailyKcal >= 10.0 -> "${snap.dailyKcal.roundToInt()}"
                snap.dailyKcal > 0.0 -> String.format(Locale.US, "%.1f", snap.dailyKcal)
                else -> "0"
            }
            val kcalTxt = "$kcalShort cal"
            val stepK = if (snap.dailySteps >= 1000L) {
                String.format(Locale.US, "%.1fk", snap.dailySteps / 1000.0)
            } else {
                "${snap.dailySteps}"
            }

            val tapIntent = Intent(applicationContext, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            }
            val tapAction = PendingIntent.getActivity(
                applicationContext,
                1000 + request.complicationInstanceId,
                tapIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val data: ComplicationData? = when (request.complicationType) {
                ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(
                    text = PlainComplicationText.Builder(kcalShort).build(),
                    contentDescription = PlainComplicationText.Builder("Kronis Energy $kcalTxt, $stepK steps").build()
                )
                    .setTitle(PlainComplicationText.Builder("KCAL").build())
                    .setTapAction(tapAction)
                    .build()

                ComplicationType.RANGED_VALUE -> RangedValueComplicationData.Builder(
                    value = snap.dailySteps.toFloat().coerceIn(0f, 10000f),
                    min = 0f,
                    max = 10000f,
                    contentDescription = PlainComplicationText.Builder("Kronis Steps $stepK / 10k").build()
                )
                    .setText(PlainComplicationText.Builder(stepK).build())
                    .setTitle(PlainComplicationText.Builder(kcalTxt).build())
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
                text = PlainComplicationText.Builder("340").build(),
                contentDescription = PlainComplicationText.Builder("Kronis Energy").build()
            )
                .setTitle(PlainComplicationText.Builder("KCAL").build())
                .build()

            ComplicationType.RANGED_VALUE -> RangedValueComplicationData.Builder(
                value = 4200f,
                min = 0f,
                max = 10000f,
                contentDescription = PlainComplicationText.Builder("Kronis Steps").build()
            )
                .setText(PlainComplicationText.Builder("4.2k").build())
                .setTitle(PlainComplicationText.Builder("340 cal").build())
                .build()

            else -> null
        }
    }
}
