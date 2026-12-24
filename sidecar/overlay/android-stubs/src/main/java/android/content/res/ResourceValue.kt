package android.content.res

/** One value of a resource file: Android's `Res_value`, with its text when it has one. */
class ResourceValue(
    @JvmField val type: Int,
    @JvmField val data: Int,
    @JvmField val text: String? = null,
) {
    val isReference: Boolean get() = type == REFERENCE || type == DYNAMIC_REFERENCE
    val isThemeAttribute: Boolean get() = type == ATTRIBUTE || type == DYNAMIC_ATTRIBUTE
    val isColor: Boolean get() = type in FIRST_COLOR..LAST_COLOR
    val isInteger: Boolean get() = type in FIRST_INT..LAST_INT

    /** The dimension in pixels, or null when this is not one. */
    fun pixels(density: Float, fontScale: Float = 1f): Float? = when {
        type == DIMENSION -> complexNumber(data) * unitSize(density, fontScale)
        type == FLOAT -> Float.fromBits(data)
        isInteger -> data.toFloat()
        else -> null
    }

    private fun unitSize(density: Float, fontScale: Float): Float = when (data and 0xF) {
        UNIT_DP -> density
        UNIT_SP -> density * fontScale
        UNIT_PT -> density * DPI / 72f
        UNIT_INCH -> density * DPI
        UNIT_MM -> density * DPI / 25.4f
        else -> 1f
    }

    /** The text Android shows for this value (`getString` of a number, for instance). */
    fun asText(): String? = when {
        type == STRING -> text
        type == FLOAT -> Float.fromBits(data).toString()
        type == BOOLEAN -> if (data != 0) "true" else "false"
        isColor -> "#%08x".format(data)
        isInteger -> data.toString()
        type == DIMENSION -> complexNumber(data).toString() + UNIT_NAMES.getOrElse(data and 0xF) { "" }
        else -> null
    }

    companion object {
        const val NULL = 0x00
        const val REFERENCE = 0x01
        const val ATTRIBUTE = 0x02
        const val STRING = 0x03
        const val FLOAT = 0x04
        const val DIMENSION = 0x05
        const val FRACTION = 0x06
        const val DYNAMIC_REFERENCE = 0x07
        const val DYNAMIC_ATTRIBUTE = 0x08
        const val FIRST_INT = 0x10
        const val HEX_INT = 0x11
        const val BOOLEAN = 0x12
        const val FIRST_COLOR = 0x1C
        const val LAST_COLOR = 0x1F
        const val LAST_INT = 0x1F
        const val UNIT_DP = 1
        const val UNIT_SP = 2
        private const val UNIT_PT = 3
        private const val UNIT_INCH = 4
        private const val UNIT_MM = 5
        private const val DPI = 160f
        private val UNIT_NAMES = listOf("px", "dip", "sp", "pt", "in", "mm")
        private val RADIX = floatArrayOf(1f / (1 shl 8), 1f / (1 shl 15), 1f / (1 shl 23), 1f / (1L shl 31))

        /** Android's packed fraction: 24 bits of mantissa and 2 bits that say where its point is. */
        fun complexNumber(data: Int): Float = (data and 0xFFFFFF00.toInt()) * RADIX[(data shr 4) and 3]

        /** Reads a value written as text (`16dp`, `#fff`, `true`, `12`), as the build tools would. */
        fun parse(raw: String): ResourceValue {
            val text = raw.trim()
            return parseColor(text) ?: parseDimension(text) ?: when (text) {
                "true" -> ResourceValue(BOOLEAN, -1)
                "false" -> ResourceValue(BOOLEAN, 0)
                "match_parent", "fill_parent" -> ResourceValue(FIRST_INT, -1)
                "wrap_content" -> ResourceValue(FIRST_INT, -2)
                else -> text.toIntOrNull()?.let { ResourceValue(FIRST_INT, it) } ?: ResourceValue(STRING, 0, raw)
            }
        }

        private fun parseColor(text: String): ResourceValue? {
            if (!text.startsWith("#")) return null
            val digits = text.substring(1)
            val wide = if (digits.length <= 4) digits.map { "$it$it" }.joinToString("") else digits
            val bits = wide.toLongOrNull(16) ?: return null
            return when (wide.length) {
                6 -> ResourceValue(FIRST_COLOR, (bits or 0xFF000000).toInt())
                8 -> ResourceValue(FIRST_COLOR, bits.toInt())
                else -> null
            }
        }

        private val DIMENSION_TEXT = Regex("(-?[0-9.]+)(dp|dip|sp|px)")

        private fun parseDimension(text: String): ResourceValue? {
            val match = DIMENSION_TEXT.matchEntire(text) ?: return null
            val number = match.groupValues[1].toFloatOrNull() ?: return null
            val unit = when (match.groupValues[2]) {
                "px" -> 0
                "sp" -> UNIT_SP
                else -> UNIT_DP
            }
            // 16 bits before the point and 8 after: enough for every size a layout names.
            return ResourceValue(DIMENSION, (Math.round(number * 256f) shl 8) or unit)
        }
    }
}
