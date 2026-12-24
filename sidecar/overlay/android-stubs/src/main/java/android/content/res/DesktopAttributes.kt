package android.content.res

import android.graphics.drawable.Drawable
import android.util.AttributeSet

/**
 * The attributes of one XML element with their values worked out: references and theme attributes
 * followed, `style="..."` filled in, sizes in pixels. What Android's `TypedArray` is to a widget.
 *
 * Desktop only. References are looked up in the resources the XML came from. (On Android a plugin's
 * layout is resolved against the app instead, where its numbers mean something else, so plugins set
 * their colours and backgrounds in code; the few that do refer to their own get what they meant.)
 */
class DesktopAttributes(private val set: AttributeSet, private val resources: Resources) {
    private val table: DesktopResourceTable? = (set as? BinaryXmlParser)?.table
    private val style: Map<String, ResourceValue> by lazy(LazyThreadSafetyMode.NONE) {
        val id = (set as? BinaryXmlParser)?.find("style")?.value?.takeIf { it.isReference }?.data ?: 0
        if (id == 0) emptyMap() else table?.style(id).orEmpty()
    }

    private fun raw(name: String): ResourceValue? = when (set) {
        is BinaryXmlParser -> set.find(name)?.value ?: style[name]
        else -> set.getAttributeValue(ANDROID, name)?.let(ResourceValue::parse)
    }

    fun has(name: String): Boolean = raw(name) != null

    /** The value with references inside the plugin followed; one to Android's resources stays. */
    private fun value(name: String): ResourceValue? {
        val raw = raw(name) ?: return null
        return if (raw.isReference) table?.value(raw.data) ?: raw else raw
    }

    fun resourceId(name: String): Int = when (set) {
        is BinaryXmlParser -> raw(name)?.takeIf { it.isReference }?.data ?: 0
        else -> set.getAttributeResourceValue(ANDROID, name, 0)
    }

    fun text(name: String): CharSequence? {
        val value = value(name) ?: return null
        if (value.isReference) return FrameworkResources.string(value.data)
        return value.asText()
    }

    fun pixels(name: String): Float? {
        val value = value(name) ?: return null
        val metrics = resources.displayMetrics
        if (value.isThemeAttribute) return DesktopTheme.pixels(value.data, metrics.density)
        return value.pixels(metrics.density)
    }

    /** A size as Android rounds it: never to nothing when the layout asked for something. */
    fun size(name: String): Int? = pixels(name)?.let(::roundSize)

    /** An offset, cut off, as Android does for margins and paddings given to `getDimensionPixelOffset`. */
    fun offset(name: String): Int? = pixels(name)?.toInt()

    /** `match_parent`, `wrap_content` or a size. */
    fun layoutSize(name: String): Int? {
        val value = value(name) ?: return null
        return if (value.isInteger) value.data else size(name)
    }

    fun number(name: String): Int? = value(name)?.takeIf { it.isInteger }?.data

    fun decimal(name: String): Float? {
        val value = value(name) ?: return null
        return if (value.type == ResourceValue.FLOAT) Float.fromBits(value.data)
        else value.takeIf { it.isInteger }?.data?.toFloat()
    }

    fun flag(name: String): Boolean? = value(name)?.takeIf { it.isInteger }?.let { it.data != 0 }

    fun colors(name: String): ColorStateList? {
        val value = value(name) ?: return null
        return when {
            value.isColor -> ColorStateList.valueOf(value.data)
            value.isThemeAttribute -> DesktopTheme.color(value.data)?.let(ColorStateList::valueOf)
            value.isReference -> FrameworkResources.color(value.data)?.let(ColorStateList::valueOf)
            value.type == ResourceValue.STRING -> value.text?.let { resources.colorsFromFile(it) }
            else -> null
        }
    }

    fun color(name: String): Int? = colors(name)?.defaultColor

    fun drawable(name: String): Drawable? {
        val raw = raw(name) ?: return null
        if (raw.isThemeAttribute) return DesktopTheme.drawable(raw.data)
        return resources.drawableOf(if (raw.isReference) raw.data else 0, value(name))
    }

    companion object {
        const val ANDROID = "http://schemas.android.com/apk/res/android"

        /** Android's `TypedValue.complexToDimensionPixelSize`. */
        fun roundSize(value: Float): Int {
            val rounded = (if (value >= 0f) value + 0.5f else value - 0.5f).toInt()
            return when {
                rounded != 0 || value == 0f -> rounded
                value > 0f -> 1
                else -> -1
            }
        }

        /** What `style="..."` names: a theme attribute or a style, by number; 0 when nothing. */
        fun styleOf(set: AttributeSet?): Int = when (set) {
            is BinaryXmlParser -> set.find("style")?.value?.data ?: 0
            else -> 0
        }

        fun of(set: AttributeSet?, context: android.content.Context?): DesktopAttributes? {
            if (set == null) return null
            val base = context?.resources ?: Resources()
            val own = (set as? BinaryXmlParser)?.table?.let { Resources(base, it) }
            return DesktopAttributes(set, own ?: base)
        }
    }
}
