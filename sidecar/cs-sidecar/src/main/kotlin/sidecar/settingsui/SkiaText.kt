package sidecar.settingsui

import android.content.res.DesktopTheme
import android.graphics.DesktopText
import android.graphics.DesktopTextLayout
import android.graphics.Typeface
import android.text.Spanned
import android.text.TextPaint
import android.text.style.CharacterStyle
import android.view.Gravity
import org.jetbrains.skia.Canvas
import org.jetbrains.skia.Data
import org.jetbrains.skia.FontMgr
import org.jetbrains.skia.FontSlant
import org.jetbrains.skia.FontStyle
import org.jetbrains.skia.paragraph.Alignment
import org.jetbrains.skia.paragraph.DecorationLineStyle
import org.jetbrains.skia.paragraph.DecorationStyle
import org.jetbrains.skia.paragraph.Direction
import org.jetbrains.skia.paragraph.FontCollection
import org.jetbrains.skia.paragraph.LineMetrics
import org.jetbrains.skia.paragraph.Paragraph
import org.jetbrains.skia.paragraph.ParagraphBuilder
import org.jetbrains.skia.paragraph.ParagraphStyle
import org.jetbrains.skia.paragraph.RectHeightMode
import org.jetbrains.skia.paragraph.RectWidthMode
import org.jetbrains.skia.paragraph.TextStyle
import org.jetbrains.skia.paragraph.TypefaceFontProvider
import kotlin.math.ceil
import kotlin.math.roundToInt
import org.jetbrains.skia.Paint as SkiaPaint

/** How tall a font's lines are, as shares of the text size. `top` and `bottom` are what only the first and last line get. */
internal data class LineShares(val top: Float, val ascent: Float, val descent: Float, val bottom: Float)

/**
 * The fonts plugin screens are drawn with. A font file in `resources/fonts` goes before the PC's own.
 * Lines are as tall as with Android's fonts whichever font is found, so that a screen keeps its layout.
 */
internal object ScreenFonts {
    private val ROBOTO = LineShares(1.0562f, 0.9277f, 0.2441f, 0.2710f)
    private val APP = LineShares(0.96f, 0.96f, 0.253f, 0.253f)
    private val BUNDLED = listOf(
        "Roboto-Regular.ttf", "Roboto-Medium.ttf", "Roboto-Bold.ttf", "Roboto-Italic.ttf", "RobotoMono-Regular.ttf",
        "GoogleSans-Regular.ttf", "GoogleSans-Medium.ttf", "GoogleSans-Bold.ttf",
    )
    private val SANS = arrayOf("Roboto", "Segoe UI", "Noto Sans", "Open Sans", "Ubuntu", "Cantarell", "DejaVu Sans", "Arial")

    val collection: FontCollection by lazy {
        val own = TypefaceFontProvider()
        for (file in BUNDLED) {
            val bytes = ScreenFonts::class.java.getResourceAsStream("/fonts/$file")?.use { it.readBytes() } ?: continue
            FontMgr.default.makeFromData(Data.makeFromBytes(bytes))?.let { own.registerTypeface(it) }
        }
        FontCollection().setAssetFontManager(own).setDefaultFontManager(FontMgr.default)
    }

    fun families(typeface: Typeface): Array<String> = when (typeface.family) {
        "monospace" -> arrayOf("Roboto Mono", "Consolas", "DejaVu Sans Mono", "Liberation Mono", "Courier New")
        "serif" -> arrayOf("Noto Serif", "Georgia", "DejaVu Serif", "Times New Roman")
        "sans-serif" -> SANS
        DesktopTheme.APP_FONT -> arrayOf("Google Sans", "Product Sans", *SANS)
        else -> arrayOf(typeface.family, *SANS)
    }

    fun shares(typeface: Typeface): LineShares = if (typeface.family == DesktopTheme.APP_FONT) APP else ROBOTO
}

/** Breaks and measures text with Skia, with Android's rules for how tall a line is. */
internal object SkiaText : DesktopText {
    private const val ELLIPSIS = "\u2026"

    override fun layout(request: DesktopText.Request): DesktopTextLayout {
        val base = TextPaint(request.paint)
        val text = request.text.toString()
        val style = ParagraphStyle().apply {
            alignment = alignmentOf(request.gravity)
            direction = if (startsRightToLeft(text)) Direction.RTL else Direction.LTR
            textStyle = styleOf(base, request)
            if (request.maxLines != Int.MAX_VALUE) maxLinesCount = request.maxLines
            if (request.ellipsize) ellipsis = ELLIPSIS
        }
        val builder = ParagraphBuilder(style, ScreenFonts.collection)
        forEachRun(request.text, base) { from, to, paint ->
            builder.pushStyle(styleOf(paint, request)).addText(text.substring(from, to)).popStyle()
        }
        return SkiaTextLayout(builder.build(), text.length, request)
    }

    /** Parts of the text that look the same, with the paint the spans over them make. */
    private inline fun forEachRun(text: CharSequence, base: TextPaint, run: (Int, Int, TextPaint) -> Unit) {
        val spanned = text as? Spanned
        var from = 0
        while (from < text.length) {
            val to = spanned?.nextSpanTransition(from, text.length, CharacterStyle::class.java) ?: text.length
            val paint = TextPaint(base).apply {
                density = android.util.DisplayMetrics.desktop().density
                linkColor = DesktopTheme.ACCENT
            }
            spanned?.getSpans(from, to, CharacterStyle::class.java)?.forEach { it.updateDrawState(paint) }
            run(from, to, paint)
            from = to
        }
    }

    private fun styleOf(paint: TextPaint, request: DesktopText.Request): TextStyle {
        val size = maxOf(paint.textSize, 1f)
        val typeface = paint.typeface
        val shares = ScreenFonts.shares(typeface)
        // Android counts whole pixels above and below the baseline and puts extra room below.
        val above = (shares.ascent * size).roundToInt()
        val below = (shares.descent * size).roundToInt()
        val line = (above + below) * request.lineSpacingMultiplier + request.lineSpacingExtra
        val weight = if (paint.isFakeBoldText) maxOf(typeface.weight, 700) else typeface.weight
        return TextStyle().apply {
            color = paint.color
            fontSize = size
            fontFamilies = ScreenFonts.families(typeface)
            fontStyle = FontStyle(weight, 5, if (typeface.isItalic) FontSlant.ITALIC else FontSlant.UPRIGHT)
            letterSpacing = paint.letterSpacing * size
            height = maxOf(line, 1f) / size
            topRatio = above / maxOf(line, 1f)
            if (paint.isUnderlineText || paint.isStrikeThruText) decorationStyle = decorationOf(paint)
            if (paint.bgColor ushr 24 != 0) background = SkiaPaint().also { it.color = paint.bgColor }
        }
    }

    private fun decorationOf(paint: TextPaint) = DecorationStyle(
        paint.isUnderlineText, false, paint.isStrikeThruText, false, paint.color, DecorationLineStyle.SOLID, 1f,
    )

    private fun alignmentOf(gravity: Int): Alignment = when {
        gravity and Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK == Gravity.END -> Alignment.END
        gravity and Gravity.HORIZONTAL_GRAVITY_MASK == Gravity.CENTER_HORIZONTAL -> Alignment.CENTER
        gravity and Gravity.HORIZONTAL_GRAVITY_MASK == Gravity.RIGHT -> Alignment.RIGHT
        else -> Alignment.START
    }

    /** Android takes the direction of a text from its first letter that has one. */
    private fun startsRightToLeft(text: String): Boolean {
        for (char in text) {
            when (Character.getDirectionality(char)) {
                Character.DIRECTIONALITY_LEFT_TO_RIGHT -> return false
                Character.DIRECTIONALITY_RIGHT_TO_LEFT, Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC -> return true
                else -> Unit
            }
        }
        return false
    }
}

/** Text broken into lines by Skia; a little lower than Skia puts it, by the room Android leaves at the top. */
internal class SkiaTextLayout(
    private val paragraph: Paragraph,
    private val length: Int,
    request: DesktopText.Request,
) : DesktopTextLayout {
    private val textWidth: Int
    private val textHeight: Int
    private val above: Int
    private val lines: Array<LineMetrics>

    init {
        val limited = request.maxWidth != Int.MAX_VALUE
        paragraph.layout(if (limited) request.maxWidth.toFloat() else Float.POSITIVE_INFINITY)
        // Nothing written has no longest line, which Skia says with a number far below zero.
        val longest = maxOf(0, ceil(paragraph.longestLine).toInt())
        textWidth = if (limited) minOf(longest, request.maxWidth) else longest
        if (!limited) paragraph.layout(textWidth.toFloat() + 1f)
        lines = paragraph.lineMetrics
        val size = maxOf(request.paint.textSize, 1f)
        val shares = ScreenFonts.shares(request.paint.typeface)
        above = maxOf(0, ceil(shares.top * size).toInt() - (shares.ascent * size).roundToInt())
        val below = maxOf(0, ceil(shares.bottom * size).toInt() - (shares.descent * size).roundToInt())
        val line = (shares.ascent * size).roundToInt() + (shares.descent * size).roundToInt()
        // The last line gets no extra room below it.
        val spare = line * (request.lineSpacingMultiplier - 1f) + request.lineSpacingExtra
        textHeight = maxOf(0, (paragraph.height - spare).roundToInt()) + above + below
    }

    fun paint(canvas: Canvas, x: Float, y: Float) {
        paragraph.paint(canvas, x, y + above)
    }

    override fun getWidth(): Int = textWidth
    override fun getHeight(): Int = textHeight
    override fun getLineCount(): Int = maxOf(1, lines.size)
    override fun getBaseline(): Int = (lines.firstOrNull()?.baseline ?: 0.0).roundToInt() + above

    override fun getLineTop(line: Int): Int =
        if (line <= 0) 0 else above + lines.take(line).sumOf { it.height }.roundToInt()

    override fun getOffsetAt(x: Float, y: Float): Int =
        paragraph.getGlyphPositionAtCoordinate(x, y - above).position.coerceIn(0, length)

    override fun getLineOf(offset: Int): Int {
        val line = lines.indexOfLast { it.startIndex <= offset }
        return maxOf(0, line)
    }

    override fun getCaretX(offset: Int): Float {
        val line = lines.getOrNull(getLineOf(offset)) ?: return 0f
        val atStart = offset <= line.startIndex
        val from = if (atStart) offset else offset - 1
        val box = paragraph.getRectsForRange(from, from + 1, RectHeightMode.MAX, RectWidthMode.TIGHT).lastOrNull()
            ?: return line.left.toFloat()
        val forwards = box.direction == Direction.LTR
        return if (forwards == atStart) box.rect.left else box.rect.right
    }
}
