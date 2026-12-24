package android.view

import android.content.res.DesktopAttributes

/** What the attributes every view understands (`android:id`, `padding`, `background`...) do to one. */
internal object ViewAttributes {
    private val VISIBILITIES = intArrayOf(View.VISIBLE, View.INVISIBLE, View.GONE)

    fun apply(view: View, a: DesktopAttributes) {
        a.resourceId("id").takeIf { it != 0 }?.let { view.id = it }
        a.drawable("background")?.let { view.background = it }
        a.colors("backgroundTint")?.let { view.backgroundTintList = it }
        padding(view, a)
        a.number("visibility")?.let { view.visibility = VISIBILITIES.getOrElse(it) { View.VISIBLE } }
        a.size("minWidth")?.let { view.minimumWidth = it }
        a.size("minHeight")?.let { view.minimumHeight = it }
        a.text("contentDescription")?.let { view.contentDescription = it }
        a.text("tag")?.let { view.tag = it }
        interaction(view, a)
        look(view, a)
        focus(view, a)
    }

    /** Which attribute wins is Android's: all sides, then two sides at once, then one. */
    private fun padding(view: View, a: DesktopAttributes) {
        val all = a.size("padding")
        val across = all ?: a.size("paddingHorizontal")
        val down = all ?: a.size("paddingVertical")
        val left = across ?: a.size("paddingStart") ?: a.size("paddingLeft")
        val right = across ?: a.size("paddingEnd") ?: a.size("paddingRight")
        val top = down ?: a.size("paddingTop")
        val bottom = down ?: a.size("paddingBottom")
        view.setPadding(
            left ?: view.paddingLeft,
            top ?: view.paddingTop,
            right ?: view.paddingRight,
            bottom ?: view.paddingBottom,
        )
    }

    private fun interaction(view: View, a: DesktopAttributes) {
        a.flag("clickable")?.let { view.isClickable = it }
        a.flag("longClickable")?.let { view.isLongClickable = it }
        a.flag("focusable")?.let { view.setFocusable(it) }
        a.flag("focusableInTouchMode")?.let { view.isFocusableInTouchMode = it }
        a.flag("enabled")?.let { view.isEnabled = it }
        a.flag("defaultFocusHighlightEnabled")?.let { view.setDefaultFocusHighlightEnabled(it) }
    }

    private fun look(view: View, a: DesktopAttributes) {
        a.decimal("alpha")?.let { view.alpha = it }
        a.pixels("elevation")?.let { view.elevation = it }
        a.pixels("translationX")?.let { view.translationX = it }
        a.pixels("translationY")?.let { view.translationY = it }
        a.decimal("rotation")?.let { view.rotation = it }
        a.decimal("scaleX")?.let { view.scaleX = it }
        a.decimal("scaleY")?.let { view.scaleY = it }
        a.drawable("foreground")?.let { view.foreground = it }
        a.number("textAlignment")?.let { view.textAlignment = it }
        a.flag("clipToOutline")?.let { view.clipToOutline = it }
        a.number("scrollbars")?.let {
            view.isHorizontalScrollBarEnabled = it and SCROLLBARS_HORIZONTAL != 0
            view.isVerticalScrollBarEnabled = it and SCROLLBARS_VERTICAL != 0
        }
    }

    private fun focus(view: View, a: DesktopAttributes) {
        fun id(name: String): Int = a.resourceId(name).takeIf { it != 0 } ?: View.NO_ID
        view.nextFocusUpId = id("nextFocusUp")
        view.nextFocusDownId = id("nextFocusDown")
        view.nextFocusLeftId = id("nextFocusLeft")
        view.nextFocusRightId = id("nextFocusRight")
        view.nextFocusForwardId = id("nextFocusForward")
    }

    private const val SCROLLBARS_HORIZONTAL = 0x100
    private const val SCROLLBARS_VERTICAL = 0x200
}
