package android.content.res

/** Which phones a variant of a resource is for: the parts of Android's `ResTable_config` that matter here. */
internal class ResourceVariant private constructor(
    val usable: Boolean,
    private val score: Int,
    val density: Int,
) {
    fun isBetterThan(other: ResourceVariant): Boolean = score > other.score

    companion object {
        /** What the desktop shows itself as: a large phone in dark mode, English, a current Android. */
        const val SDK = 34
        private const val SMALLEST_WIDTH_DP = 411
        private const val LANDSCAPE = 2
        private const val NOT_NIGHT = 0x10
        private const val NIGHT = 0x20
        private const val NORMAL_MODE = 1

        fun read(bytes: ResourceBytes, at: Int): ResourceVariant {
            val size = bytes.i32(at)
            fun byte(offset: Int) = if (offset < size) bytes.u8(at + offset) else 0
            fun short(offset: Int) = if (offset + 1 < size) bytes.u16(at + offset) else 0

            val english = byte(8) == 'e'.code && byte(9) == 'n'.code
            val anyLanguage = byte(8) == 0
            val density = short(14)
            val sdk = short(24)
            val uiMode = byte(29)
            val smallestWidth = short(30)
            val night = uiMode and 0x30
            val mode = uiMode and 0x0F
            val usable = short(4) == 0 && (anyLanguage || english) && byte(12) != LANDSCAPE &&
                sdk <= SDK && smallestWidth <= SMALLEST_WIDTH_DP && short(34) <= SMALLEST_WIDTH_DP * 2 &&
                night != NOT_NIGHT && (mode == 0 || mode == NORMAL_MODE)
            var score = sdk
            if (english) score += 100_000
            score += smallestWidth * 10
            if (night == NIGHT) score += 50_000
            // Any density can be scaled; larger pictures look better scaled down than small ones scaled up.
            score += density.coerceAtMost(640) / 10
            return ResourceVariant(usable, score, density)
        }
    }
}
