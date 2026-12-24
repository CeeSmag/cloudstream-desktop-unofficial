package android.content.res

/**
 * The few names and values of Android's own resources (`@android:...`, `?android:attr/...`) that
 * plugin layouts refer to by number. Numbers are from Android's `public-final.xml`; they never change.
 */
internal object FrameworkResources {
    private val attributes: Map<Int, String> = buildMap {
        fun run(first: Int, names: String) = names.split(' ').forEachIndexed { i, name ->
            if (name != "-") put(first + i, name)
        }
        run(0x01010034, "textAppearance")
        run(0x01010095, "textSize typeface textStyle textColor textColorHighlight textColorHint textColorLink")
        run(0x010100ab, "ellipsize marqueeRepeatLimit theme - gravity autoLink linksClickable entries layout_gravity")
        run(0x010100c4, "orientation")
        run(0x010100d0, "id tag scrollX scrollY background padding paddingLeft paddingTop paddingRight paddingBottom")
        run(0x010100da, "focusable focusableInTouchMode visibility fitsSystemWindows scrollbars")
        run(0x010100e5, "clickable longClickable")
        run(0x010100ea, "clipChildren clipToPadding")
        run(0x010100f4, "layout_width layout_height layout_margin layout_marginLeft layout_marginTop layout_marginRight")
        run(0x010100fa, "layout_marginBottom")
        run(0x01010119, "src - - - scaleType adjustViewBounds maxWidth maxHeight tint")
        run(0x01010128, "weightSum divider dividerHeight")
        run(0x01010136, "max progress secondaryProgress indeterminate")
        run(0x0101013f, "minWidth minHeight")
        run(0x0101014f, "text hint textScaleX cursorVisible maxLines lines height minLines maxEms ems width")
        run(0x0101015d, "singleLine")
        run(0x0101016d, "drawableTop drawableBottom drawableLeft drawableRight drawablePadding")
        run(0x01010181, "layout_weight")
        run(0x01010217, "lineSpacingExtra lineSpacingMultiplier")
        run(0x01010220, "inputType")
        run(0x01010273, "contentDescription")
        run(0x0101031f, "alpha")
        run(0x0101038c, "textAllCaps")
        run(0x010103ac, "fontFamily")
        run(0x010103b3, "paddingStart paddingEnd layout_marginStart layout_marginEnd")
        run(0x01010440, "elevation")
        run(0x010104b6, "letterSpacing")
    }

    private val colors: Map<Int, Int> = mapOf(
        0x01060000 to 0xFFAAAAAA.toInt(),
        0x0106000b to 0xFFFFFFFF.toInt(),
        0x0106000c to 0xFF000000.toInt(),
        0x0106000d to 0x00000000,
        0x01060012 to 0xFF33B5E5.toInt(),
        0x01060013 to 0xFF0099CC.toInt(),
        0x01060014 to 0xFF99CC00.toInt(),
        0x01060015 to 0xFF669900.toInt(),
        0x01060016 to 0xFFFF4444.toInt(),
        0x01060017 to 0xFFCC0000.toInt(),
        0x01060018 to 0xFFAA66CC.toInt(),
        0x01060019 to 0xFFFFBB33.toInt(),
        0x0106001a to 0xFFFF8800.toInt(),
        0x0106001b to 0xFF00DDFF.toInt(),
    )

    private val strings: Map<Int, String> = mapOf(
        0x01040000 to "Cancel",
        0x01040001 to "Copy",
        0x01040003 to "Cut",
        0x01040009 to "Cancel",
        0x0104000a to "OK",
        0x0104000b to "Paste",
        0x0104000d to "Select all",
        0x01040013 to "OK",
    )

    fun attributeName(id: Int): String? = attributes[id]
    fun color(id: Int): Int? = colors[id]
    fun string(id: Int): String? = strings[id]
}
