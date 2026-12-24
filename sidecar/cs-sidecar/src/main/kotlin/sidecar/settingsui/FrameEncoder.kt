package sidecar.settingsui

import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorType
import org.jetbrains.skia.ImageInfo
import org.jetbrains.skia.Surface
import java.io.ByteArrayOutputStream
import java.util.Base64
import java.util.zip.Deflater

/** The part of the screen that shows something, returned to the trusted Rust/Slint host over JSON-lines RPC. */
data class EncodedFrame(
    /** Where the part is on the screen, in pixels. */
    val x: Int,
    val y: Int,
    val width: Int,
    val height: Int,
    val zlibRgbaBase64: String,
)

/**
 * Turns the drawn screen into straight RGBA8888 bytes, compressed with fast zlib (level 1) and
 * base64-encoded. What is around the windows is see-through and left out, and a picture that is the
 * same as the last one is not sent again.
 */
internal class FrameEncoder {
    private var last: ByteArray? = null
    private var lastBox: Box? = null

    private data class Box(val left: Int, val top: Int, val right: Int, val bottom: Int) {
        val width get() = right - left
        val height get() = bottom - top
    }

    /** The host lost its picture, so the next one is sent whatever it shows. */
    fun forget() {
        last = null
        lastBox = null
    }

    /** `null` when nothing is to be seen, or nothing changed. */
    fun encode(surface: Surface): EncodedFrame? {
        val pixels = readPixels(surface)
        val box = boxAround(pixels, surface.width, surface.height) ?: return null
        val part = crop(pixels, surface.width, box)
        if (box == lastBox && part.contentEquals(last)) return null
        last = part
        lastBox = box
        return EncodedFrame(box.left, box.top, box.width, box.height, Base64.getEncoder().encodeToString(deflateFast(part)))
    }

    private fun readPixels(surface: Surface): ByteArray {
        val info = ImageInfo(surface.width, surface.height, ColorType.RGBA_8888, ColorAlphaType.UNPREMUL)
        org.jetbrains.skia.Bitmap().use { bitmap ->
            check(bitmap.allocPixels(info)) { "no memory for ${surface.width}x${surface.height} pixels" }
            check(surface.readPixels(bitmap, 0, 0)) { "the drawn screen cannot be read" }
            return checkNotNull(bitmap.readPixels(info, surface.width * BYTES)) { "the drawn screen cannot be read" }
        }
    }

    private fun boxAround(pixels: ByteArray, width: Int, height: Int): Box? {
        var top = 0
        while (top < height && firstSeen(pixels, width, top) < 0) top++
        if (top == height) return null
        var bottom = height
        while (firstSeen(pixels, width, bottom - 1) < 0) bottom--
        var left = width
        var right = 0
        for (y in top until bottom) {
            val first = firstSeen(pixels, width, y)
            if (first in 0 until left) left = first
            right = maxOf(right, lastSeen(pixels, width, y, right))
        }
        return Box(left, top, right, bottom)
    }

    private fun firstSeen(pixels: ByteArray, width: Int, y: Int): Int {
        var at = y * width * BYTES + ALPHA
        for (x in 0 until width) {
            if (pixels[at] != 0.toByte()) return x
            at += BYTES
        }
        return -1
    }

    /** One past the last seen pixel of the row, looking no further left than [until]. */
    private fun lastSeen(pixels: ByteArray, width: Int, y: Int, until: Int): Int {
        for (x in width - 1 downTo until) {
            if (pixels[(y * width + x) * BYTES + ALPHA] != 0.toByte()) return x + 1
        }
        return until
    }

    private fun crop(pixels: ByteArray, width: Int, box: Box): ByteArray {
        if (box.width == width && box.height * width * BYTES == pixels.size) return pixels
        val part = ByteArray(box.width * box.height * BYTES)
        for (row in 0 until box.height) {
            val from = ((box.top + row) * width + box.left) * BYTES
            pixels.copyInto(part, row * box.width * BYTES, from, from + box.width * BYTES)
        }
        return part
    }

    internal companion object {
        private const val BYTES = 4
        private const val ALPHA = 3

        fun deflateFast(raw: ByteArray): ByteArray {
            val deflater = Deflater(Deflater.BEST_SPEED)
            try {
                deflater.setInput(raw)
                deflater.finish()
                val out = ByteArrayOutputStream((raw.size / 8).coerceAtLeast(1024))
                val buf = ByteArray(16 * 1024)
                while (!deflater.finished()) {
                    val count = deflater.deflate(buf)
                    if (count > 0) out.write(buf, 0, count) else break
                }
                return out.toByteArray()
            } finally {
                deflater.end()
            }
        }
    }
}
