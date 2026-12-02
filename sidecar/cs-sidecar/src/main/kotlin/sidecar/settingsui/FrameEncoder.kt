package sidecar.settingsui

import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorType
import org.jetbrains.skia.Image
import org.jetbrains.skia.ImageInfo
import java.io.ByteArrayOutputStream
import java.util.Base64
import java.util.zip.Deflater

/** Encoded frame returned to the trusted Rust/Slint host over JSON-lines RPC. */
data class EncodedFrame(
    val width: Int,
    val height: Int,
    val zlibRgbaBase64: String,
)

/**
 * Converts a Skia [Image] to straight RGBA8888 bytes compressed with fast zlib (level 1) and
 * base64-encoded. Keeps dark settings UI frames around 30–65 KB with ~3 ms encode time and zero
 * extra Rust dependencies (`flate2` is already in the workspace).
 */
internal object FrameEncoder {
    const val MIN_LOGICAL_SIZE = 160
    const val MAX_LOGICAL_SIZE = 960
    const val MAX_PHYSICAL_SIZE = 1920
    const val MIN_SCALE = 1.0f
    const val MAX_SCALE = 2.0f

    fun clampLogical(value: Int, fallback: Int): Int =
        (if (value > 0) value else fallback).coerceIn(MIN_LOGICAL_SIZE, MAX_LOGICAL_SIZE)

    fun clampScale(scale: Float): Float =
        if (scale.isFinite()) scale.coerceIn(MIN_SCALE, MAX_SCALE) else 1.0f

    fun physicalDimension(logical: Int, scale: Float): Int =
        (logical * clampScale(scale)).toInt().coerceIn(MIN_LOGICAL_SIZE, MAX_PHYSICAL_SIZE)

    fun encode(image: Image): EncodedFrame {
        val width = image.width.coerceIn(1, MAX_PHYSICAL_SIZE)
        val height = image.height.coerceIn(1, MAX_PHYSICAL_SIZE)
        val info = ImageInfo(width, height, ColorType.RGBA_8888, ColorAlphaType.UNPREMUL)
        val bitmap = Bitmap()
        try {
            check(bitmap.allocPixels(info)) { "Failed to allocate ${width}x${height} RGBA bitmap" }
            check(image.readPixels(bitmap)) { "Failed to read Skia image pixels" }
            val rgba = bitmap.readPixels(info, width * 4, 0, 0)
                ?: error("Bitmap.readPixels returned null for ${width}x${height}")
            return EncodedFrame(
                width = width,
                height = height,
                zlibRgbaBase64 = Base64.getEncoder().encodeToString(deflateFast(rgba)),
            )
        } finally {
            bitmap.close()
        }
    }

    internal fun deflateFast(raw: ByteArray): ByteArray {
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
