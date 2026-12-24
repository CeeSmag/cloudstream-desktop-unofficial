package android.widget

import android.content.res.DesktopAttributes
import android.graphics.Typeface
import android.text.TextUtils
import android.util.TypedValue

/** What the attributes of a text (`android:text`, `textSize`, `maxLines`...) do to a text view. */
internal object TextAttributes {
    fun apply(view: TextView, a: DesktopAttributes) {
        a.pixels("textSize")?.let { view.setTextSize(TypedValue.COMPLEX_UNIT_PX, it) }
        typeface(view, a)
        a.colors("textColor")?.let(view::setTextColor)
        a.colors("textColorHint")?.let(view::setHintTextColor)
        a.colors("textColorLink")?.let(view::setLinkTextColor)
        a.flag("textAllCaps")?.let { view.isAllCaps = it }
        a.decimal("letterSpacing")?.let { view.letterSpacing = it }
        a.number("gravity")?.let { view.gravity = it }
        lines(view, a)
        size(view, a)
        drawables(view, a)
        a.text("hint")?.let(view::setHint)
        a.text("text")?.let(view::setText)
    }

    private fun typeface(view: TextView, a: DesktopAttributes) {
        val style = a.number("textStyle") ?: Typeface.NORMAL
        val family = a.text("fontFamily")?.toString() ?: TYPEFACES[a.number("typeface") ?: 0]
        val weight = a.number("textFontWeight")
        if (family == null && style == Typeface.NORMAL && weight == null) return
        val base = if (family != null) Typeface.create(family, Typeface.NORMAL) else view.typeface
        view.typeface = when {
            weight != null -> Typeface.create(base, weight, style and Typeface.ITALIC != 0)
            else -> Typeface.create(base, style)
        }
    }

    private fun lines(view: TextView, a: DesktopAttributes) {
        val extra = a.pixels("lineSpacingExtra") ?: view.lineSpacingExtra
        val multiplier = a.decimal("lineSpacingMultiplier") ?: view.lineSpacingMultiplier
        view.setLineSpacing(extra, multiplier)
        a.number("inputType")?.let { view.inputType = it }
        if (a.flag("singleLine") == true) view.setSingleLine(true)
        a.number("maxLines")?.let { view.maxLines = it }
        a.number("lines")?.let(view::setLines)
        a.number("minLines")?.let(view::setMinLines)
        a.number("ellipsize")?.let { view.ellipsize = TRUNCATIONS.getOrNull(it) }
        a.number("imeOptions")?.let { view.imeOptions = it }
    }

    private fun size(view: TextView, a: DesktopAttributes) {
        a.size("maxWidth")?.let(view::setMaxWidth)
        a.size("maxHeight")?.let(view::setMaxHeight)
        a.size("width")?.let(view::setWidth)
        a.size("height")?.let(view::setHeight)
        a.number("ems")?.let(view::setEms)
        a.number("maxEms")?.let(view::setMaxEms)
        a.number("minEms")?.let(view::setMinEms)
    }

    private fun drawables(view: TextView, a: DesktopAttributes) {
        a.size("drawablePadding")?.let { view.compoundDrawablePadding = it }
        val left = a.drawable("drawableStart") ?: a.drawable("drawableLeft") ?: a.drawable("drawableStartCompat")
        val top = a.drawable("drawableTop") ?: a.drawable("drawableTopCompat")
        val right = a.drawable("drawableEnd") ?: a.drawable("drawableRight") ?: a.drawable("drawableEndCompat")
        val bottom = a.drawable("drawableBottom") ?: a.drawable("drawableBottomCompat")
        if (left != null || top != null || right != null || bottom != null) {
            (a.colors("drawableTint") ?: a.colors("drawableTintCompat"))?.let(view::setCompoundDrawableTintList)
            view.setCompoundDrawablesWithIntrinsicBounds(left, top, right, bottom)
        }
    }

    private val TYPEFACES = arrayOf(null, "sans-serif", "serif", "monospace")

    /** `android:ellipsize` as the build tools number it: 0 is none. */
    private val TRUNCATIONS = listOf(
        null,
        TextUtils.TruncateAt.START,
        TextUtils.TruncateAt.MIDDLE,
        TextUtils.TruncateAt.END,
        TextUtils.TruncateAt.MARQUEE,
    )
}
