package dev.kronis.watchprobe

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.Icon
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.PhotoImageComplicationData
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.data.SmallImage
import androidx.wear.watchface.complications.data.SmallImageComplicationData
import androidx.wear.watchface.complications.data.SmallImageType
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationRequest
import java.util.Calendar
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/**
 * Renders live task-colored TimeBlock intervals across two concentric 12-hour rings
 * (Inner ring = 00:00-12:00 AM, Outer ring = 12:00-24:00 PM) aligned 1:1 with
 * the 12-hour analog hour hand, rendered at 240x240 ARGB_8888 to stay safely
 * under Binder IPC limits.
 */
class KronisTimelineRingComplicationService : ComplicationDataSourceService() {

    override fun onComplicationRequest(
        request: ComplicationRequest,
        listener: ComplicationRequestListener
    ) {
        WatchFaceState.loadFreshAsync(applicationContext) { snap ->
            val bmp = renderTimelineOverlay(snap)
            val icon = Icon.createWithBitmap(bmp)

            val data: ComplicationData? = when (request.complicationType) {
                ComplicationType.SMALL_IMAGE -> SmallImageComplicationData.Builder(
                    smallImage = SmallImage.Builder(icon, SmallImageType.PHOTO).build(),
                    contentDescription = PlainComplicationText.Builder("Kronis 24h Double-Lap Task Timeline").build()
                ).build()

                ComplicationType.PHOTO_IMAGE -> PhotoImageComplicationData.Builder(
                    photoImage = icon,
                    contentDescription = PlainComplicationText.Builder("Kronis 24h Double-Lap Task Timeline").build()
                ).build()

                ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(
                    text = PlainComplicationText.Builder(snap.activeTitle.take(7)).build(),
                    contentDescription = PlainComplicationText.Builder("Kronis 24h Timeline").build()
                ).build()

                else -> null
            }
            listener.onComplicationData(data)
        }
    }

    override fun getPreviewData(type: ComplicationType): ComplicationData? {
        val sample = WatchFaceSnapshot(
            activeTitle = "Coding",
            activeColorHex = "#22C55E",
            activeStartMs = System.currentTimeMillis() - 1_200_000L,
            dailySteps = 2400L,
            dailyKcal = 180.0,
            hrBpm = 72.0,
            batteryPct = 80,
            gpsMode = "desk",
            staticZone = "home",
            pendingAlertTitle = "",
            syncOk = true,
            sunriseFrac = 6.25f / 24f,
            sunsetFrac = 17.75f / 24f,
            arcSpans = listOf(
                WatchArcSpan(0.56f, 0.92f, "#6C63FF", isActive = false, isPast = true),
                WatchArcSpan(0.92f, 1.0f, "#334155", isActive = false, isPast = true),
                WatchArcSpan(0.0f, 0.27f, "#334155", isActive = false, isPast = false),
                WatchArcSpan(0.27f, 0.42f, "#F59E0B", isActive = false, isPast = false),
                WatchArcSpan(0.42f, 0.56f, "#22C55E", isActive = true, isPast = false)
            ),
            updatedAtMs = System.currentTimeMillis(),
            themeId = WatchMenuCache.read(applicationContext).themeId,
            activeIcon = "code-tags"
        )
        val icon = Icon.createWithBitmap(renderTimelineOverlay(sample))
        return when (type) {
            ComplicationType.SMALL_IMAGE -> SmallImageComplicationData.Builder(
                smallImage = SmallImage.Builder(icon, SmallImageType.PHOTO).build(),
                contentDescription = PlainComplicationText.Builder("Kronis 24h Task Timeline").build()
            ).build()
            ComplicationType.PHOTO_IMAGE -> PhotoImageComplicationData.Builder(
                photoImage = icon,
                contentDescription = PlainComplicationText.Builder("Kronis 24h Task Timeline").build()
            ).build()
            ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(
                text = PlainComplicationText.Builder("24h").build(),
                contentDescription = PlainComplicationText.Builder("Kronis 24h Task Timeline").build()
            ).build()
            else -> null
        }
    }

    private fun renderTimelineOverlay(snap: WatchFaceSnapshot): Bitmap {
        val size = 300
        val scale = size / 450f
        val bmp = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        val c = size / 2f
        val palette = WatchMenuCache.paletteFor(snap.themeId)

        // 1. Theme-synced circular watch dial base + inner theme glow
        paint.style = Paint.Style.FILL
        paint.shader = RadialGradient(
            c,
            c,
            c,
            intArrayOf(palette.surface, palette.bg),
            floatArrayOf(0.58f, 1.0f),
            Shader.TileMode.CLAMP
        )
        canvas.drawCircle(c, c, c, paint)
        paint.shader = null

        paint.color = palette.accentDim
        paint.alpha = if (palette.isLight) 75 else 110
        canvas.drawCircle(c, c, 136f * scale, paint)

        // Inner guilloche chapter ring synced to palette border
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 1.5f * scale
        paint.color = palette.border2
        paint.alpha = if (palette.isLight) 160 else 190
        canvas.drawCircle(c, c, 136f * scale, paint)

        // Subtle numeral-to-timeline separator ring
        paint.strokeWidth = 1.1f * scale
        paint.color = palette.border2
        paint.alpha = if (palette.isLight) 135 else 155
        canvas.drawCircle(c, c, 171f * scale, paint)

        // Outer theme bezel accent ring
        paint.strokeWidth = 3.0f * scale
        paint.color = palette.accent
        paint.alpha = if (palette.isLight) 215 else 170
        canvas.drawCircle(c, c, c - 3.0f * scale, paint)

        // Concentric double-lap 12h rings cleanly inside the Roman numeral ring:
        // Inner AM (00:00..12:00) radius 148*scale, Outer PM (12:00..24:00) radius 161*scale
        val amR = 148f * scale
        val pmR = 161f * scale
        val amRect = RectF(c - amR, c - amR, c + amR, c + amR)
        val pmRect = RectF(c - pmR, c - pmR, c + pmR, c + pmR)

        // Subtle AM/PM track grooves
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 8.5f * scale
        paint.color = palette.surface2
        paint.alpha = if (palette.isLight) 205 else 160
        canvas.drawCircle(c, c, amR, paint)
        canvas.drawCircle(c, c, pmR, paint)

        // 60 minute marks + 12 cardinal/hour marks around outer dial bezel
        for (idx in 0 until 60) {
            val isHour = idx % 5 == 0
            val isCardinal = idx % 15 == 0
            val angleRad = Math.toRadians(-90.0 + idx * 6.0)
            val outer = (if (isCardinal) 217f else if (isHour) 216f else 215f) * scale
            val inner = (if (isCardinal) 200f else if (isHour) 203f else 208f) * scale
            paint.strokeWidth = (if (isCardinal) 3.2f else if (isHour) 2.1f else 1.1f) * scale
            paint.color = when {
                isCardinal -> palette.accent
                isHour -> palette.text
                else -> palette.text2
            }
            paint.alpha = when {
                isCardinal -> 245
                isHour -> 220
                else -> 130
            }
            canvas.drawLine(
                c + inner * cos(angleRad).toFloat(),
                c + inner * sin(angleRad).toFloat(),
                c + outer * cos(angleRad).toFloat(),
                c + outer * sin(angleRad).toFloat(),
                paint
            )
        }

        // Classical serif Roman numerals positioned inside the chapter marks (r=185*scale)
        val romanNumerals = arrayOf(
            "XII", "I", "II", "III", "IV", "V",
            "VI", "VII", "VIII", "IX", "X", "XI"
        )
        val romanPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
            textAlign = Paint.Align.CENTER
            typeface = Typeface.create(Typeface.SERIF, Typeface.BOLD)
        }
        val romanRadius = 185f * scale
        for (hour in 0 until 12) {
            val isCardinal = hour % 3 == 0
            val angleRad = Math.toRadians(-90.0 + hour * 30.0)
            val nx = c + romanRadius * cos(angleRad).toFloat()
            val ny = c + romanRadius * sin(angleRad).toFloat()
            romanPaint.textSize = (if (isCardinal) 15.5f else 12.5f) * scale
            romanPaint.color = if (isCardinal) palette.accentText else palette.text
            romanPaint.alpha = if (isCardinal) 250 else 218
            val fm = romanPaint.fontMetrics
            val baselineY = ny - (fm.ascent + fm.descent) / 2f
            canvas.drawText(romanNumerals[hour], nx, baselineY, romanPaint)
        }

        // High-contrast backing surfaces for WFF text slots (so light themes remain crisp behind bright WFF text)
        val cardFill = when (palette.id) {
            "paper" -> Color.parseColor("#211b17")
            "chalk" -> Color.parseColor("#162033")
            else -> palette.surface2
        }
        val cardStroke = palette.accent

        // Upper 12h KRONIS crest pill + theme-synced KRONIS wordmark above WFF Date
        val topRect = RectF(120f * scale, 91f * scale, 330f * scale, 148f * scale)
        paint.style = Paint.Style.FILL
        paint.color = cardFill
        paint.alpha = if (palette.isLight) 236 else 185
        canvas.drawRoundRect(topRect, 14f * scale, 14f * scale, paint)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 1.6f * scale
        paint.color = cardStroke
        paint.alpha = 205
        canvas.drawRoundRect(topRect, 14f * scale, 14f * scale, paint)

        val crestPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
            color = palette.accentText
            alpha = 250
            textSize = 14.5f * scale
            textAlign = Paint.Align.CENTER
            typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
            letterSpacing = 0.14f
        }
        canvas.drawText("KRONIS", c, 111f * scale, crestPaint)

        // 9h Heart Rate subdial (cx=105, cy=225, r=45) & 3h Energy subdial (cx=345, cy=225, r=45)
        for (cxSub in floatArrayOf(105f * scale, 345f * scale)) {
            val cySub = 225f * scale
            val subR = 45f * scale
            paint.style = Paint.Style.FILL
            paint.color = cardFill
            paint.alpha = if (palette.isLight) 236 else 210
            canvas.drawCircle(cxSub, cySub, subR, paint)
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 2.0f * scale
            paint.color = cardStroke
            paint.alpha = 185
            canvas.drawCircle(cxSub, cySub, subR, paint)
        }

        // 6h Active block capsule fill & bottom telemetry pill
        val capRect = RectF(92f * scale, 284f * scale, 358f * scale, 346f * scale)
        paint.style = Paint.Style.FILL
        paint.color = cardFill
        paint.alpha = if (palette.isLight) 238 else 215
        canvas.drawRoundRect(capRect, 31f * scale, 31f * scale, paint)

        val botRect = RectF(100f * scale, 351f * scale, 350f * scale, 381f * scale)
        paint.color = cardFill
        paint.alpha = if (palette.isLight) 225 else 175
        canvas.drawRoundRect(botRect, 15f * scale, 15f * scale, paint)

        paint.style = Paint.Style.STROKE
        paint.strokeCap = Paint.Cap.BUTT

        // Draw past (rolling-24h yesterday tail) first at ~48% opacity, then today's spans at full opacity
        val orderedSpans = snap.arcSpans.sortedBy { if (it.isPast) 0 else 1 }
        for (sp in orderedSpans) {
            val s = sp.startFrac.coerceIn(0f, 1f)
            val e = sp.endFrac.coerceIn(s, 1f)
            if (e <= s) continue

            val baseColor = parseSafeColor(sp.colorHex, "#6C63FF")
            paint.color = baseColor
            paint.alpha = when {
                sp.isPast -> 122
                sp.isActive -> 252
                else -> 230
            }
            paint.strokeWidth = (if (sp.isActive) 11.5f else 9.0f) * scale

            // First 12-hour lap: 00:00 -> 12:00
            if (s < 0.5f) {
                val segEnd = min(e, 0.5f)
                val startDeg = -90f + (s / 0.5f) * 360f
                val sweep = max(2.0f, ((segEnd - s) / 0.5f) * 360f)
                canvas.drawArc(amRect, startDeg, sweep, false, paint)
            }

            // Second 12-hour lap: 12:00 -> 24:00
            if (e > 0.5f) {
                val segStart = max(s, 0.5f)
                val startDeg = -90f + ((segStart - 0.5f) / 0.5f) * 360f
                val sweep = max(2.0f, ((e - segStart) / 0.5f) * 360f)
                canvas.drawArc(pmRect, startDeg, sweep, false, paint)
            }
        }

        // Fallback active segment if no arcSpans loaded yet
        val cal = Calendar.getInstance()
        val nowFrac = (cal.get(Calendar.HOUR_OF_DAY) * 3600 +
            cal.get(Calendar.MINUTE) * 60 +
            cal.get(Calendar.SECOND)) / 86400f
        val activeCol = parseSafeColor(snap.activeColorHex, "#6C63FF")
        if (orderedSpans.isEmpty()) {
            paint.color = activeCol
            paint.alpha = 210
            paint.strokeWidth = 9.5f * scale
            if (nowFrac < 0.5f) {
                canvas.drawArc(amRect, -90f, max(6f, (nowFrac / 0.5f) * 360f), false, paint)
            } else {
                canvas.drawArc(pmRect, -90f, max(6f, ((nowFrac - 0.5f) / 0.5f) * 360f), false, paint)
            }
        }

        // Sunrise amber & Sunset rose dots at true 12h lap positions
        drawMarkerOn12hLap(canvas, paint, c, amR, pmR, snap.sunriseFrac, Color.parseColor("#F59E0B"), 4.2f * scale)
        drawMarkerOn12hLap(canvas, paint, c, amR, pmR, snap.sunsetFrac, Color.parseColor("#FB7185"), 4.2f * scale)

        // Live NOW orb colored with the active task color on active AM/PM ring
        drawMarkerOn12hLap(canvas, paint, c, amR, pmR, nowFrac, Color.parseColor("#FFFFFF"), 5.5f * scale, haloColor = activeCol)

        // Dynamic task-colored glow rim + Material icon badge inside 6 o'clock capsule (x=92..358, y=284..346 @450px)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 3.2f * scale
        paint.color = activeCol
        paint.alpha = 235
        canvas.drawRoundRect(
            RectF(92f * scale, 284f * scale, 358f * scale, 346f * scale),
            31f * scale,
            31f * scale,
            paint
        )

        val badgeCx = 120f * scale
        val badgeCy = 315f * scale
        val badgeR = 19f * scale
        paint.style = Paint.Style.FILL
        paint.color = activeCol
        paint.alpha = 48
        canvas.drawCircle(badgeCx, badgeCy, badgeR, paint)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 1.8f * scale
        paint.alpha = 215
        canvas.drawCircle(badgeCx, badgeCy, badgeR, paint)
        WatchMaterialIcons.drawIcon(
            canvas = canvas,
            icon = snap.activeIcon,
            fallbackNameOrTitle = snap.activeTitle,
            cx = badgeCx,
            cy = badgeCy,
            sizePx = 22f * scale,
            color = activeCol,
            overridePath = snap.activeIconPath
        )

        // Central theme-synced pinion ring behind hands
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 2.4f * scale
        paint.color = palette.accent
        paint.alpha = 220
        canvas.drawCircle(c, c, 13f * scale, paint)

        return bmp
    }

    private fun drawMarkerOn12hLap(
        canvas: Canvas,
        paint: Paint,
        center: Float,
        amR: Float,
        pmR: Float,
        dayFrac: Float,
        fillColor: Int,
        radius: Float,
        haloColor: Int? = null
    ) {
        val f = dayFrac.coerceIn(0f, 1f)
        val isPm = f >= 0.5f
        val r = if (isPm) pmR else amR
        val lapFrac = if (isPm) (f - 0.5f) / 0.5f else f / 0.5f
        val rad = Math.toRadians((-90.0 + lapFrac * 360.0))
        val mx = center + r * cos(rad).toFloat()
        val my = center + r * sin(rad).toFloat()

        paint.style = Paint.Style.FILL
        if (haloColor != null) {
            paint.color = haloColor
            paint.alpha = 230
            canvas.drawCircle(mx, my, radius + 1.5f, paint)
        }
        paint.color = fillColor
        paint.alpha = 255
        canvas.drawCircle(mx, my, radius, paint)
    }

    private fun parseSafeColor(hex: String, fallback: String): Int {
        return try {
            Color.parseColor(if (hex.startsWith("#")) hex else "#$hex")
        } catch (_: Exception) {
            Color.parseColor(fallback)
        }
    }
}
