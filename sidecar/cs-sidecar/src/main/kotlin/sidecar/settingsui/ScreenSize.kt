package sidecar.settingsui

import kotlin.math.roundToInt

/**
 * The phone screen plugin settings are shown on: as wide as a common phone and as tall as the app's
 * window has room for, drawn a little larger in a large window. Layouts come out as on a phone.
 */
data class ScreenSize(
    /** In real pixels. */
    val width: Int,
    val height: Int,
    /** Real pixels per dp, the density Android's views see. */
    val density: Float,
    /** Real pixels per pixel of the app's window. */
    val scale: Float,
) {
    /** After the app's window changed: views keep their sizes in pixels, so the density stays as it was. */
    fun resizedTo(windowWidth: Int, windowHeight: Int): ScreenSize {
        val tall = minOf(windowHeight.coerceAtLeast(SMALLEST) * scale, LARGEST_PIXELS.toFloat())
        val wide = minOf(windowWidth.coerceAtLeast(SMALLEST) * scale, PHONE_WIDTH_DP * density)
        return copy(width = wide.roundToInt(), height = tall.roundToInt())
    }

    companion object {
        private const val PHONE_WIDTH_DP = 411f
        private const val PHONE_HEIGHT_DP = 868f
        private const val LARGEST_ZOOM = 1.35f
        private const val SMALLEST = 160
        private const val LARGEST_PIXELS = 1920
        private const val LARGEST_SCALE = 4f

        /** For a window of this many logical pixels on a display with this scale factor. */
        fun fitting(windowWidth: Int, windowHeight: Int, displayScale: Float): ScreenSize {
            val wide = windowWidth.coerceIn(SMALLEST, LARGEST_PIXELS)
            val tall = windowHeight.coerceIn(SMALLEST, LARGEST_PIXELS)
            val wanted = if (displayScale.isFinite()) displayScale.coerceIn(1f, LARGEST_SCALE) else 1f
            // A very tall picture is drawn with fewer pixels and enlarged by the app.
            val scale = minOf(wanted, LARGEST_PIXELS / tall.toFloat())
            val zoom = (tall / PHONE_HEIGHT_DP).coerceIn(1f, LARGEST_ZOOM)
            val width = minOf(wide.toFloat(), PHONE_WIDTH_DP * zoom)
            return ScreenSize((width * scale).roundToInt(), (tall * scale).roundToInt(), zoom * scale, scale)
        }
    }
}
