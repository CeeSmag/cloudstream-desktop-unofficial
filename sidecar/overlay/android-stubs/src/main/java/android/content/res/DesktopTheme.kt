package android.content.res

import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.StateListDrawable
import android.graphics.drawable.WidgetDrawable

/**
 * CloudStream's own look, from the official app's `values/styles.xml` (`AppTheme`, a dark
 * `Theme.Material3`) and `values/colors.xml`: what a plugin's screen gets when it does not say
 * otherwise, and what `?attr/...` in its layouts means.
 */
object DesktopTheme {
    const val PRIMARY = 0xFF3D50FA.toInt()
    const val ON_PRIMARY = Color.WHITE
    const val ACCENT = 0xFF3B65F5.toInt()
    const val TEXT = 0xFFE9EAEE.toInt()
    const val GRAY_TEXT = 0xFF9BA0A4.toInt()
    const val PRIMARY_BLACK = 0xFF111111.toInt()
    const val PRIMARY_GRAY = 0xFF2B2C30.toInt()
    const val ICON_GRAY = 0xFF1C1C20.toInt()
    const val BOX = 0xFF161616.toInt()
    const val ICON = 0xFF9BA0A6.toInt()
    const val SWITCH_THUMB_OFF = 0xFFBDBDBD.toInt()

    /** The app's font (`@font/google_sans`), used where the app's styles name it. */
    const val APP_FONT = "google-sans"

    /** `colorControlHighlight` is the text colour; Android draws a ripple at most half opaque. */
    const val RIPPLE = 0x33E9EAEE

    private val colors: Map<Int, Int> = mapOf(
        0x01010030 to TEXT, // colorForeground
        0x01010031 to PRIMARY_BLACK, // colorBackground
        0x01010036 to TEXT, // textColorPrimary
        0x01010038 to GRAY_TEXT, // textColorSecondary
        0x01010098 to TEXT, // textColor
        0x0101009a to GRAY_TEXT, // textColorHint
        0x0101009b to ACCENT, // textColorLink
        0x01010212 to GRAY_TEXT, // textColorTertiary
        0x01010433 to PRIMARY, // colorPrimary
        0x01010434 to 0xFF3700B3.toInt(), // colorPrimaryDark
        0x01010435 to ACCENT, // colorAccent
        0x01010429 to ICON, // colorControlNormal
        0x0101042a to PRIMARY, // colorControlActivated
        0x0101042c to RIPPLE, // colorControlHighlight
    )

    private val dimensionsDp: Map<Int, Float> = mapOf(
        0x0101004d to 64f, // listPreferredItemHeight
        0x01010386 to 48f, // listPreferredItemHeightSmall
        0x010103a3 to 16f, // listPreferredItemPaddingLeft
        0x010103a4 to 16f, // listPreferredItemPaddingRight
        0x010103bd to 16f, // listPreferredItemPaddingStart
        0x010103be to 16f, // listPreferredItemPaddingEnd
        0x010102eb to 56f, // actionBarSize
    )

    fun color(attribute: Int): Int? = colors[attribute]

    fun pixels(attribute: Int, density: Float): Float? = dimensionsDp[attribute]?.let { it * density }

    fun drawable(attribute: Int): Drawable? = when (attribute) {
        0x0101030e, 0x0101030f -> selectable(ColorDrawable(Color.WHITE))
        0x0101045c, 0x0101045d -> selectable(GradientDrawable().apply { setShape(GradientDrawable.OVAL) })
        else -> colors[attribute]?.let(::ColorDrawable)
    }

    private fun selectable(mask: Drawable) = RippleDrawable(ColorStateList.valueOf(RIPPLE), null, mask)

    /** `dialog__window_background`: what the app gives its alert dialogs. */
    @JvmStatic
    fun alertBackground(density: Float): Drawable = GradientDrawable().apply {
        setColor(PRIMARY_BLACK)
        setCornerRadius(10f * density)
    }

    /** Material's window behind a plain `Dialog`, which the app does not restyle: inset by 16 dp. */
    @JvmStatic
    fun dialogBackground(density: Float): Drawable {
        val shape = GradientDrawable().apply {
            setColor(DIALOG)
            setCornerRadius(4f * density)
        }
        return InsetDrawable(shape, (16f * density).toInt())
    }

    /** The dark Holo button (`btn_default_holo_dark`) the app's `buttonStyle` is based on. */
    @JvmStatic
    fun holoButton(density: Float): Drawable {
        fun face(color: Int): Drawable = GradientDrawable().apply {
            setColor(color)
            setCornerRadius(2f * density)
        }
        val states = StateListDrawable().apply {
            addState(intArrayOf(android.R.attr.state_pressed), face(0xFF33B5E5.toInt()))
            addState(intArrayOf(-android.R.attr.state_enabled), face(0x33666666))
            addState(intArrayOf(android.R.attr.state_focused), face(0xFF2A6A80.toInt()))
            addState(intArrayOf(android.R.attr.state_hovered), face(0xFF4A4A4A.toInt()))
            addState(intArrayOf(), face(0xFF3F3F3F.toInt()))
        }
        val edge = (4 * density).toInt()
        return HoloButton(InsetDrawable(states, edge), (12 * density).toInt(), (4 * density).toInt())
    }

    /** The room the picture file of a Holo button leaves around the text. */
    private class HoloButton(face: Drawable, private val across: Int, private val down: Int) :
        InsetDrawable(face, 0) {
        override fun getPadding(padding: Rect): Boolean {
            padding.set(across, down, across, down)
            return true
        }
    }

    /** The line below a text field. */
    @JvmStatic
    fun editTextBackground(density: Float): Drawable = WidgetDrawable(WidgetDrawable.Kind.TEXT_FIELD, density)

    /** Material's dark popup menu. */
    @JvmStatic
    fun menuBackground(density: Float): Drawable = GradientDrawable().apply {
        setColor(DIALOG)
        setCornerRadius(4f * density)
    }

    private const val DIALOG = 0xFF424242.toInt()

    /** `rounded_dialog`, tinted: what the app gives its bottom sheets. */
    @JvmStatic
    fun sheetBackground(density: Float): Drawable = GradientDrawable().apply {
        setColor(PRIMARY_BLACK)
        val r = 16f * density
        setCornerRadii(floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f))
    }
}
