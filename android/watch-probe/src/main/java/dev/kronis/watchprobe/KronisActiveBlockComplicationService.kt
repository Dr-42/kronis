package dev.kronis.watchprobe

import android.app.PendingIntent
import android.content.Intent
import android.graphics.Color
import android.graphics.drawable.Icon
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.LongTextComplicationData
import androidx.wear.watchface.complications.data.MonochromaticImage
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationRequest
import java.util.Locale

class KronisActiveBlockComplicationService : ComplicationDataSourceService() {

    override fun onComplicationRequest(
        request: ComplicationRequest,
        listener: ComplicationRequestListener
    ) {
        WatchFaceState.loadFreshAsync(applicationContext) { snap ->
            val now = System.currentTimeMillis()
            val hasAlert = snap.pendingAlertTitle.isNotEmpty()
            val durStr = if (snap.activeStartMs > 0L) formatShortDuration(now - snap.activeStartMs) else ""

            val mainText = when {
                hasAlert -> "-> ${snap.pendingAlertTitle}?"
                durStr.isNotEmpty() -> "${snap.activeTitle} · $durStr"
                else -> snap.activeTitle
            }

            val gpsShort = when (snap.gpsMode) {
                "phone_gps", "phone_nearby" -> "PH GPS"
                "watch_gps", "watch_fallback" -> "WT GPS"
                "charging" -> "CHG"
                else -> snap.staticZone.ifEmpty { if (snap.syncOk) "SYNC" else "LOCAL" }.uppercase(Locale.US)
            }
            val titleText = "KRONIS · $gpsShort"

            val tapIntent = Intent(applicationContext, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            }
            val tapAction = PendingIntent.getActivity(
                applicationContext,
                request.complicationInstanceId,
                tapIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val iconBmp = WatchMaterialIcons.renderBitmap(
                icon = snap.activeIcon,
                fallbackNameOrTitle = snap.activeTitle,
                sizePx = 48,
                color = Color.WHITE,
                overridePath = snap.activeIconPath
            )
            val monoIcon = MonochromaticImage.Builder(Icon.createWithBitmap(iconBmp)).build()

            val data: ComplicationData? = when (request.complicationType) {
                ComplicationType.LONG_TEXT -> LongTextComplicationData.Builder(
                    text = PlainComplicationText.Builder(mainText).build(),
                    contentDescription = PlainComplicationText.Builder("Kronis active block: $mainText").build()
                )
                    .setTitle(PlainComplicationText.Builder(titleText).build())
                    .setMonochromaticImage(monoIcon)
                    .setTapAction(tapAction)
                    .build()

                ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(
                    text = PlainComplicationText.Builder(
                        if (hasAlert) "${snap.pendingAlertTitle.take(6)}?" else snap.activeTitle.take(7)
                    ).build(),
                    contentDescription = PlainComplicationText.Builder("Kronis active block: $mainText").build()
                )
                    .setTitle(PlainComplicationText.Builder(durStr.ifEmpty { gpsShort }).build())
                    .setMonochromaticImage(monoIcon)
                    .setTapAction(tapAction)
                    .build()

                else -> null
            }

            listener.onComplicationData(data)
        }
    }

    override fun getPreviewData(type: ComplicationType): ComplicationData? {
        return when (type) {
            ComplicationType.LONG_TEXT -> LongTextComplicationData.Builder(
                text = PlainComplicationText.Builder("Coding · 24m").build(),
                contentDescription = PlainComplicationText.Builder("Kronis Active Block").build()
            )
                .setTitle(PlainComplicationText.Builder("KRONIS · DESK").build())
                .build()

            ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(
                text = PlainComplicationText.Builder("Coding").build(),
                contentDescription = PlainComplicationText.Builder("Kronis Active Block").build()
            )
                .setTitle(PlainComplicationText.Builder("24m").build())
                .build()

            else -> null
        }
    }

    private fun formatShortDuration(ms: Long): String {
        if (ms <= 0L) return "0m"
        val mins = ms / 60_000L
        val h = mins / 60L
        val m = mins % 60L
        return if (h > 0L) "${h}h${m}m" else "${m}m"
    }
}
