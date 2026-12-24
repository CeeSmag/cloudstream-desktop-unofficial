package sidecar.settingsui

import android.graphics.Bitmap
import android.graphics.DesktopCanvas
import android.graphics.DesktopTextLayout
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PorterDuff
import android.graphics.PorterDuffColorFilter
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient
import org.jetbrains.skia.BlendMode
import org.jetbrains.skia.Canvas
import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorFilter
import org.jetbrains.skia.FilterMipmap
import org.jetbrains.skia.FilterMode
import org.jetbrains.skia.Image
import org.jetbrains.skia.ImageInfo
import org.jetbrains.skia.Matrix33
import org.jetbrains.skia.MipmapMode
import org.jetbrains.skia.PaintMode
import org.jetbrains.skia.PaintStrokeCap
import org.jetbrains.skia.PaintStrokeJoin
import org.jetbrains.skia.PathBuilder
import org.jetbrains.skia.PathEffect
import org.jetbrains.skia.PathFillMode
import org.jetbrains.skia.Point3
import org.jetbrains.skia.Rect
import org.jetbrains.skia.SamplingMode
import org.jetbrains.skia.ShadowUtils
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.WeakHashMap
import org.jetbrains.skia.Paint as SkiaPaint
import org.jetbrains.skia.Path as SkiaPath
import org.jetbrains.skia.Shader as SkiaShader

/** Draws what Android's views draw with Skia, the library Android itself draws with. */
internal class SkiaCanvas(
    private val canvas: Canvas,
    private val density: Float,
    private val screenWidth: Float,
) : DesktopCanvas {
    override fun save() {
        canvas.save()
    }

    override fun saveLayerAlpha(left: Float, top: Float, right: Float, bottom: Float, alpha: Float) {
        SkiaPaint().use { paint ->
            paint.setAlphaf(alpha)
            canvas.saveLayer(Rect.makeLTRB(left, top, maxOf(left, right), maxOf(top, bottom)), paint)
        }
    }

    override fun restore() {
        canvas.restore()
    }

    override fun concat(matrix: Matrix) {
        val values = FloatArray(9)
        matrix.getValues(values)
        canvas.concat(Matrix33(*values))
    }

    override fun clipRect(left: Float, top: Float, right: Float, bottom: Float) {
        canvas.clipRect(Rect.makeLTRB(left, top, maxOf(left, right), maxOf(top, bottom)), true)
    }

    override fun clipPath(path: Path) {
        toSkia(path).use { canvas.clipPath(it, true) }
    }

    override fun drawColor(color: Int) {
        canvas.drawPaint(SkiaPaint().also { it.color = color })
    }

    override fun drawPath(path: Path, paint: Paint) {
        toSkia(path).use { outline -> toSkia(paint).use { canvas.drawPath(outline, it) } }
    }

    override fun drawBitmap(bitmap: Bitmap, target: RectF, paint: Paint?) {
        val image = SkiaBitmaps.imageOf(bitmap) ?: return
        val from = Rect.makeWH(image.width.toFloat(), image.height.toFloat())
        val to = Rect.makeLTRB(target.left, target.top, maxOf(target.left, target.right), maxOf(target.top, target.bottom))
        val smooth: SamplingMode = FilterMipmap(FilterMode.LINEAR, MipmapMode.LINEAR)
        (paint?.let(::toSkia) ?: SkiaPaint()).use { canvas.drawImageRect(image, from, to, smooth, it, true) }
    }

    override fun drawText(text: DesktopTextLayout, x: Float, y: Float) {
        (text as? SkiaTextLayout)?.paint(canvas, x, y)
    }

    /** Android's light: far above the middle of the top edge of the screen, and rather large. */
    override fun drawShadow(outline: Path, elevation: Float, alpha: Float) {
        val light = Point3(screenWidth / 2f, 0f, LIGHT_HEIGHT_DP * density)
        val ambient = (AMBIENT * alpha * 255f).toInt() shl 24
        val spot = (SPOT * alpha * 255f).toInt() shl 24
        toSkia(outline).use { path ->
            ShadowUtils.drawShadow(
                canvas, path, Point3(0f, 0f, elevation), light, LIGHT_RADIUS_DP * density, ambient, spot, false, false,
            )
        }
    }

    private companion object {
        const val LIGHT_HEIGHT_DP = 500f
        const val LIGHT_RADIUS_DP = 800f
        const val AMBIENT = 0.039f
        const val SPOT = 0.19f
    }
}

private fun toSkia(path: Path): SkiaPath {
    val builder = PathBuilder()
    builder.setFillType(if (path.fillType == Path.FillType.EVEN_ODD) PathFillMode.EVEN_ODD else PathFillMode.WINDING)
    path.read { step, v, at ->
        when (step) {
            Path.MOVE -> builder.moveTo(v[at], v[at + 1])
            Path.LINE -> builder.lineTo(v[at], v[at + 1])
            Path.QUAD -> builder.quadTo(v[at], v[at + 1], v[at + 2], v[at + 3])
            Path.CUBIC -> builder.cubicTo(v[at], v[at + 1], v[at + 2], v[at + 3], v[at + 4], v[at + 5])
            else -> builder.closePath()
        }
    }
    return builder.use { it.detach() }
}

private fun toSkia(paint: Paint): SkiaPaint = SkiaPaint().apply {
    isAntiAlias = true
    color = paint.color
    mode = when (paint.style) {
        Paint.Style.STROKE -> PaintMode.STROKE
        Paint.Style.FILL_AND_STROKE -> PaintMode.STROKE_AND_FILL
        else -> PaintMode.FILL
    }
    strokeWidth = paint.strokeWidth
    strokeCap = when (paint.strokeCap) {
        Paint.Cap.ROUND -> PaintStrokeCap.ROUND
        Paint.Cap.SQUARE -> PaintStrokeCap.SQUARE
        else -> PaintStrokeCap.BUTT
    }
    strokeJoin = when (paint.strokeJoin) {
        Paint.Join.ROUND -> PaintStrokeJoin.ROUND
        Paint.Join.BEVEL -> PaintStrokeJoin.BEVEL
        else -> PaintStrokeJoin.MITER
    }
    paint.dashes?.takeIf { it.size >= 2 && it.size % 2 == 0 }?.let { pathEffect = PathEffect.makeDash(it, 0f) }
    paint.shader?.let { shader = toSkia(it) }
    (paint.colorFilter as? PorterDuffColorFilter)?.let { colorFilter = ColorFilter.makeBlend(it.color, toSkia(it.mode)) }
}

private fun toSkia(shader: Shader): SkiaShader? = when (shader) {
    is LinearGradient -> shader.points.let { SkiaShader.makeLinearGradient(it[0], it[1], it[2], it[3], shader.colors, shader.stops) }
    is RadialGradient ->
        SkiaShader.makeRadialGradient(shader.centerX, shader.centerY, maxOf(shader.radius, 0.01f), shader.colors, shader.stops)
    is SweepGradient -> SkiaShader.makeSweepGradient(shader.centerX, shader.centerY, shader.colors, shader.stops)
    else -> null
}

/** Android's names for the same rules; its multiply is Skia's modulate. */
private fun toSkia(mode: PorterDuff.Mode): BlendMode = when (mode) {
    PorterDuff.Mode.MULTIPLY -> BlendMode.MODULATE
    PorterDuff.Mode.ADD -> BlendMode.PLUS
    else -> BlendMode.valueOf(mode.name)
}

/** Skia's copies of the pictures that are drawn, each made once per change. Main thread only. */
internal object SkiaBitmaps {
    private class Copy(val generation: Int, val image: Image)

    private val copies = WeakHashMap<Bitmap, Copy>()

    /** For drawing, which only the main thread does: a picture that has not changed is copied once. */
    fun imageOf(bitmap: Bitmap): Image? {
        if (bitmap.isRecycled) return null
        copies[bitmap]?.takeIf { it.generation == bitmap.generationId }?.let { return it.image }
        return copyOf(bitmap).also { copies[bitmap] = Copy(bitmap.generationId, it) }
    }

    /** The picture as it is now, for any thread. */
    fun copyOf(bitmap: Bitmap): Image {
        val pixels = bitmap.peekPixels()
        val bytes = ByteBuffer.allocate(pixels.size * 4).order(ByteOrder.LITTLE_ENDIAN)
        bytes.asIntBuffer().put(pixels)
        val info = ImageInfo(bitmap.width, bitmap.height, org.jetbrains.skia.ColorType.BGRA_8888, ColorAlphaType.UNPREMUL)
        return Image.makeRaster(info, bytes.array(), bitmap.width * 4)
    }

    /** Reads PNG, JPEG, WebP and GIF; `null` for anything else and for pictures too large to keep. */
    fun decode(bytes: ByteArray, offset: Int, length: Int): Bitmap? = runCatching {
        Image.makeFromEncoded(bytes.copyOfRange(offset, offset + length)).use { image ->
            if (image.width.toLong() * image.height > Bitmap.MAX_PIXELS) return null
            val info = ImageInfo(image.width, image.height, org.jetbrains.skia.ColorType.BGRA_8888, ColorAlphaType.UNPREMUL)
            org.jetbrains.skia.Bitmap().use { copy ->
                if (!copy.allocPixels(info) || !image.readPixels(copy)) return null
                val raw = copy.readPixels(info, image.width * 4) ?: return null
                val colors = IntArray(image.width * image.height)
                ByteBuffer.wrap(raw).order(ByteOrder.LITTLE_ENDIAN).asIntBuffer().get(colors)
                Bitmap.createBitmap(colors, image.width, image.height, Bitmap.Config.ARGB_8888)
            }
        }
    }.getOrNull()
}
