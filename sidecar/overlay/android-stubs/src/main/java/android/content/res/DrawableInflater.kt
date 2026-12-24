package android.content.res

import android.graphics.Color
import android.graphics.DesktopGraphics
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.StateListDrawable
import android.util.StateSet
import org.xmlpull.v1.XmlPullParser

/** Makes drawables from a plugin's `res/drawable` files: shapes, selectors, layers, icons and pictures. */
internal object DrawableInflater {
    /** How deep drawables may name each other; a file that names itself must not end the plugin. */
    private const val MAX_DEPTH = 12
    private val depth = ThreadLocal.withInitial { 0 }

    fun fromFile(resources: Resources, table: DesktopResourceTable?, name: String, pictureDensity: Float): Drawable? {
        if (table == null || depth.get() >= MAX_DEPTH) return null
        val bytes = table.file(name) ?: return null
        depth.set(depth.get() + 1)
        try {
            if (!name.endsWith(".xml")) {
                val bitmap = DesktopGraphics.images().decode(bytes, 0, bytes.size) ?: return null
                return BitmapDrawable(bitmap, resources.displayMetrics.density / pictureDensity)
            }
            val parser = BinaryXmlParser.of(bytes, table) ?: return null
            val root = XmlElement.read(parser, resources) ?: return null
            return inflate(root, resources)
        } finally {
            depth.set(depth.get() - 1)
        }
    }

    private fun inflate(element: XmlElement, resources: Resources): Drawable? = when (element.name) {
        "shape" -> shape(element)
        "selector" -> selector(element, resources)
        "layer-list" -> layers(element, resources)
        "ripple" -> ripple(element, resources)
        "inset" -> inset(element, resources)
        "vector" -> VectorInflater(element, resources.displayMetrics.density).drawable()
        "bitmap", "nine-patch" -> element.attributes.drawable("src")?.also { it.setTintList(element.attributes.colors("tint")) }
        "color" -> element.attributes.color("color")?.let(::ColorDrawable)
        else -> null
    }

    /** What an `<item>`, `<inset>`... shows: its `drawable`, its `color`, or the element inside it. */
    private fun content(element: XmlElement, resources: Resources): Drawable? =
        element.attributes.drawable("drawable")
            ?: element.children.firstOrNull()?.let { inflate(it, resources) }

    private fun shape(element: XmlElement): Drawable {
        val drawable = GradientDrawable()
        drawable.setShape(element.attributes.number("shape") ?: GradientDrawable.RECTANGLE)
        for (part in element.children) {
            val a = part.attributes
            when (part.name) {
                "solid" -> a.colors("color")?.let(drawable::setColor)
                "gradient" -> gradient(drawable, a)
                "stroke" -> drawable.setStroke(
                    a.size("width") ?: 0,
                    a.colors("color") ?: ColorStateList.valueOf(Color.TRANSPARENT),
                    a.pixels("dashWidth") ?: 0f,
                    a.pixels("dashGap") ?: 0f,
                )
                "corners" -> corners(drawable, a)
                "size" -> drawable.setSize(a.size("width") ?: -1, a.size("height") ?: -1)
                "padding" ->
                    drawable.setPadding(a.offset("left") ?: 0, a.offset("top") ?: 0, a.offset("right") ?: 0, a.offset("bottom") ?: 0)
            }
        }
        return drawable
    }

    private fun corners(drawable: GradientDrawable, a: DesktopAttributes) {
        val all = a.pixels("radius") ?: 0f
        drawable.setCornerRadius(all)
        val names = listOf("topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius")
        if (names.none(a::has)) return
        val each = names.map { a.pixels(it) ?: all }
        drawable.setCornerRadii(FloatArray(8) { each[it / 2] })
    }

    private fun gradient(drawable: GradientDrawable, a: DesktopAttributes) {
        val start = a.color("startColor") ?: Color.TRANSPARENT
        val end = a.color("endColor") ?: Color.TRANSPARENT
        val centre = a.color("centerColor")
        drawable.setColors(if (centre != null) intArrayOf(start, centre, end) else intArrayOf(start, end))
        drawable.setGradientType(a.number("type") ?: GradientDrawable.LINEAR_GRADIENT)
        drawable.setGradientRadius(a.pixels("gradientRadius") ?: 0f)
        val angle = Math.floorMod((a.decimal("angle") ?: 0f).toInt(), 360)
        drawable.orientation = when (angle) {
            45 -> GradientDrawable.Orientation.BL_TR
            90 -> GradientDrawable.Orientation.BOTTOM_TOP
            135 -> GradientDrawable.Orientation.BR_TL
            180 -> GradientDrawable.Orientation.RIGHT_LEFT
            225 -> GradientDrawable.Orientation.TR_BL
            270 -> GradientDrawable.Orientation.TOP_BOTTOM
            315 -> GradientDrawable.Orientation.TL_BR
            else -> GradientDrawable.Orientation.LEFT_RIGHT
        }
    }

    private fun selector(element: XmlElement, resources: Resources): Drawable {
        val list = StateListDrawable()
        for (item in element.children) {
            content(item, resources)?.let { list.addState(states(item.attributes), it) }
        }
        return list
    }

    /** The `state_...` attributes of a selector's item: wanted states, or minus the state when refused. */
    private fun states(attributes: DesktopAttributes): IntArray =
        STATES.mapNotNull { (name, id) -> attributes.flag(name)?.let { if (it) id else -id } }.toIntArray()

    private fun layers(element: XmlElement, resources: Resources): Drawable {
        val items = element.children.filter { it.name == "item" }.mapNotNull { item ->
            content(item, resources)?.let { item.attributes to it }
        }
        val drawable = LayerDrawable(items.map { it.second }.toTypedArray())
        items.forEachIndexed { i, (a, _) ->
            drawable.setId(i, a.resourceId("id"))
            val left = a.offset("start") ?: a.offset("left") ?: 0
            val right = a.offset("end") ?: a.offset("right") ?: 0
            drawable.setLayerInset(i, left, a.offset("top") ?: 0, right, a.offset("bottom") ?: 0)
            drawable.setLayerSize(i, a.size("width") ?: -1, a.size("height") ?: -1)
            drawable.setLayerGravity(i, a.number("gravity") ?: 0)
        }
        return drawable
    }

    private fun ripple(element: XmlElement, resources: Resources): Drawable {
        val items = element.children.filter { it.name == "item" }
        val mask = items.firstOrNull { it.attributes.resourceId("id") == android.R.id.mask }
        val shown = items.filter { it !== mask }.mapNotNull { content(it, resources) }
        val content = if (shown.size > 1) LayerDrawable(shown.toTypedArray()) else shown.firstOrNull()
        return RippleDrawable(element.attributes.colors("color"), content, mask?.let { content(it, resources) })
    }

    private fun inset(element: XmlElement, resources: Resources): Drawable? {
        val inner = content(element, resources) ?: return null
        val a = element.attributes
        val all = a.offset("inset") ?: 0
        fun side(name: String) = a.offset(name) ?: all
        return InsetDrawable(inner, side("insetLeft"), side("insetTop"), side("insetRight"), side("insetBottom"))
    }

    /** A `<selector>` of colours. */
    fun colors(resources: Resources, parser: BinaryXmlParser): ColorStateList? {
        val root = XmlElement.read(parser, resources)?.takeIf { it.name == "selector" } ?: return null
        val items = root.children.mapNotNull { item ->
            val color = item.attributes.color("color") ?: return@mapNotNull null
            val alpha = item.attributes.decimal("alpha") ?: 1f
            states(item.attributes) to Color.multiplyAlpha(color, (alpha * 255).toInt().coerceIn(0, 255))
        }
        if (items.isEmpty()) return null
        return ColorStateList(items.map { it.first }.toTypedArray(), items.map { it.second }.toIntArray())
    }

    private val STATES = listOf(
        "state_focused" to android.R.attr.state_focused,
        "state_window_focused" to android.R.attr.state_window_focused,
        "state_enabled" to android.R.attr.state_enabled,
        "state_checkable" to android.R.attr.state_checkable,
        "state_checked" to android.R.attr.state_checked,
        "state_selected" to android.R.attr.state_selected,
        "state_pressed" to android.R.attr.state_pressed,
        "state_activated" to android.R.attr.state_activated,
        "state_hovered" to android.R.attr.state_hovered,
    )
}

/** An XML element with everything in it, so drawables can be made from the outside in. */
internal class XmlElement private constructor(val name: String, val attributes: DesktopAttributes) {
    val children = ArrayList<XmlElement>()

    companion object {
        private const val MAX_DEPTH = 64

        fun read(parser: BinaryXmlParser, resources: Resources): XmlElement? {
            val open = ArrayDeque<XmlElement>()
            var root: XmlElement? = null
            var event = parser.getEventType()
            while (event != XmlPullParser.END_DOCUMENT) {
                if (event == XmlPullParser.START_TAG && open.size < MAX_DEPTH) {
                    val element = XmlElement(parser.name.orEmpty(), DesktopAttributes(parser.snapshot(), resources))
                    open.lastOrNull()?.children?.add(element)
                    if (root == null) root = element
                    open.addLast(element)
                } else if (event == XmlPullParser.END_TAG && open.isNotEmpty()) {
                    open.removeLast()
                }
                event = parser.next()
            }
            return root
        }
    }
}
