package android.content.res

import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.graphics.drawable.VectorDrawable
import kotlin.math.abs
import kotlin.math.acos
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt

/** Makes an icon from a `<vector>`: its size, its groups and the outlines in them. */
internal class VectorInflater(private val vector: XmlElement, private val density: Float) {
    private val shapes = ArrayList<VectorDrawable.Shape>()

    fun drawable(): Drawable {
        val a = vector.attributes
        val width = a.pixels("viewportWidth") ?: a.decimal("viewportWidth") ?: DEFAULT_SIZE
        val height = a.pixels("viewportHeight") ?: a.decimal("viewportHeight") ?: DEFAULT_SIZE
        vector.children.forEach { add(it, Matrix()) }
        val drawable = VectorDrawable(
            a.size("width") ?: (DEFAULT_SIZE * density).toInt(),
            a.size("height") ?: (DEFAULT_SIZE * density).toInt(),
            width,
            height,
            a.decimal("alpha") ?: 1f,
            shapes,
        )
        drawable.setTintList(a.colors("tint"))
        return drawable
    }

    private fun add(element: XmlElement, outer: Matrix) {
        val a = element.attributes
        when (element.name) {
            "group" -> group(element, outer)
            "clip-path", "path" -> {
                val shape = VectorDrawable.Shape()
                shape.path = PathData.parse(a.text("pathData")?.toString().orEmpty()).apply { transform(outer) }
                shape.clip = element.name == "clip-path"
                if (a.number("fillType") == 1) shape.path.fillType = Path.FillType.EVEN_ODD
                shape.fillColor = a.color("fillColor") ?: Color.TRANSPARENT
                shape.strokeColor = a.color("strokeColor") ?: Color.TRANSPARENT
                shape.strokeWidth = a.decimal("strokeWidth") ?: 0f
                shape.fillAlpha = a.decimal("fillAlpha") ?: 1f
                shape.strokeAlpha = a.decimal("strokeAlpha") ?: 1f
                shape.cap = Paint.Cap.entries.getOrElse(a.number("strokeLineCap") ?: 0) { Paint.Cap.BUTT }
                shape.join = Paint.Join.entries.getOrElse(a.number("strokeLineJoin") ?: 0) { Paint.Join.MITER }
                shapes += shape
            }
        }
    }

    private fun group(element: XmlElement, outer: Matrix) {
        val a = element.attributes
        fun number(name: String, default: Float) = a.decimal(name) ?: default
        val own = VectorDrawable.groupMatrix(
            number("pivotX", 0f),
            number("pivotY", 0f),
            number("rotation", 0f),
            floatArrayOf(number("scaleX", 1f), number("scaleY", 1f), number("translateX", 0f), number("translateY", 0f)),
        )
        own.postConcat(outer)
        val clips = ArrayList<Int>()
        element.children.forEach {
            if (it.name == "clip-path") clips += shapes.size
            add(it, own)
        }
        // A clip holds for the rest of its group and no further.
        clips.forEach { shapes[it].clipped = shapes.size - it - 1 }
    }

    private companion object {
        const val DEFAULT_SIZE = 24f
    }
}

/** SVG path texts (`M12,2L4,5v6...`), as `pathData` holds them. */
internal object PathData {
    /** Values each command takes. */
    private val COUNTS = mapOf('m' to 2, 'l' to 2, 'h' to 1, 'v' to 1, 'c' to 6, 's' to 4, 'q' to 4, 't' to 2, 'a' to 7, 'z' to 0)

    fun parse(text: String): Path = Builder(text).build()

    private class Builder(private val text: String) {
        private val path = Path()
        private var at = 0
        private var x = 0f
        private var y = 0f
        private var startX = 0f
        private var startY = 0f

        /** The control point a following smooth curve mirrors. */
        private var controlX = 0f
        private var controlY = 0f

        fun build(): Path {
            var command = ' '
            while (true) {
                skipSeparators()
                if (at >= text.length) return path
                if (text[at].isLetter()) {
                    command = text[at++]
                } else if (command == 'm' || command == 'M') {
                    // Points after a move are lines.
                    command = if (command == 'm') 'l' else 'L'
                }
                val count = COUNTS[command.lowercaseChar()] ?: return path
                val values = FloatArray(count)
                for (i in 0 until count) {
                    values[i] = (if (command.lowercaseChar() == 'a' && i in 3..4) flag() else number()) ?: return path
                }
                apply(command, values)
                if (count == 0) command = ' '
            }
        }

        private fun skipSeparators() {
            while (at < text.length && (text[at].isWhitespace() || text[at] == ',')) at++
        }

        /** Arc flags are one digit and may touch what follows: `a1,1 0 012,2`. */
        private fun flag(): Float? {
            skipSeparators()
            val digit = text.getOrNull(at) ?: return null
            at++
            return if (digit == '1') 1f else if (digit == '0') 0f else null
        }

        private fun number(): Float? {
            skipSeparators()
            val from = at
            var point = false
            var exponent = false
            while (at < text.length) {
                val c = text[at]
                val start = at == from || text[at - 1] == 'e' || text[at - 1] == 'E'
                val part = c.isDigit() || (c == '-' || c == '+') && start || c == '.' && !point && !exponent ||
                    (c == 'e' || c == 'E') && !exponent && at > from
                if (!part) break
                if (c == '.') point = true
                if (c == 'e' || c == 'E') exponent = true
                at++
            }
            return text.substring(from, at).toFloatOrNull()
        }

        private fun apply(command: Char, v: FloatArray) {
            val dx = if (command.isLowerCase()) x else 0f
            val dy = if (command.isLowerCase()) y else 0f
            when (command.lowercaseChar()) {
                'm' -> {
                    move(v[0] + dx, v[1] + dy)
                    startX = x
                    startY = y
                    path.moveTo(x, y)
                }
                'l' -> line(v[0] + dx, v[1] + dy)
                'h' -> line(v[0] + dx, y)
                'v' -> line(x, v[0] + dy)
                'c' -> cubic(v[0] + dx, v[1] + dy, v[2] + dx, v[3] + dy, v[4] + dx, v[5] + dy)
                's' -> cubic(2 * x - controlX, 2 * y - controlY, v[0] + dx, v[1] + dy, v[2] + dx, v[3] + dy)
                'q' -> quad(v[0] + dx, v[1] + dy, v[2] + dx, v[3] + dy)
                't' -> quad(2 * x - controlX, 2 * y - controlY, v[0] + dx, v[1] + dy)
                'a' -> arc(v, v[5] + dx, v[6] + dy)
                'z' -> {
                    path.close()
                    move(startX, startY)
                }
            }
        }

        private fun move(toX: Float, toY: Float) {
            x = toX
            y = toY
            controlX = toX
            controlY = toY
        }

        private fun line(toX: Float, toY: Float) {
            path.lineTo(toX, toY)
            move(toX, toY)
        }

        private fun cubic(x1: Float, y1: Float, x2: Float, y2: Float, toX: Float, toY: Float) {
            path.cubicTo(x1, y1, x2, y2, toX, toY)
            move(toX, toY)
            controlX = x2
            controlY = y2
        }

        private fun quad(x1: Float, y1: Float, toX: Float, toY: Float) {
            path.quadTo(x1, y1, toX, toY)
            move(toX, toY)
            controlX = x1
            controlY = y1
        }

        /** An SVG arc, from its end points to the circle it lies on (SVG 1.1, appendix F.6). */
        private fun arc(v: FloatArray, toX: Float, toY: Float) {
            var rx = abs(v[0]).toDouble()
            var ry = abs(v[1]).toDouble()
            if (rx == 0.0 || ry == 0.0 || (toX == x && toY == y)) {
                line(toX, toY)
                return
            }
            val turn = Math.toRadians(v[2].toDouble())
            val halfX = (x - toX) / 2.0
            val halfY = (y - toY) / 2.0
            val px = cos(turn) * halfX + sin(turn) * halfY
            val py = -sin(turn) * halfX + cos(turn) * halfY
            val tooSmall = px * px / (rx * rx) + py * py / (ry * ry)
            if (tooSmall > 1) {
                rx *= sqrt(tooSmall)
                ry *= sqrt(tooSmall)
            }
            val top = rx * rx * ry * ry - rx * rx * py * py - ry * ry * px * px
            val factor = sqrt((top / (rx * rx * py * py + ry * ry * px * px)).coerceAtLeast(0.0)) *
                if (v[3] == v[4]) -1 else 1
            val cx = factor * rx * py / ry
            val cy = -factor * ry * px / rx
            val from = angle(1.0, 0.0, (px - cx) / rx, (py - cy) / ry)
            var sweep = angle((px - cx) / rx, (py - cy) / ry, (-px - cx) / rx, (-py - cy) / ry)
            if (v[4] == 0f && sweep > 0) sweep -= 2 * Math.PI
            if (v[4] != 0f && sweep < 0) sweep += 2 * Math.PI

            val part = Path()
            part.addArc(
                RectF(-rx.toFloat(), -ry.toFloat(), rx.toFloat(), ry.toFloat()),
                Math.toDegrees(from).toFloat(),
                Math.toDegrees(sweep).toFloat(),
            )
            val place = Matrix()
            place.setTranslate(cx.toFloat(), cy.toFloat())
            place.postRotate(v[2])
            place.postTranslate((x + toX) / 2f, (y + toY) / 2f)
            part.transform(place)
            // Everything but the arc's own start, which is where the outline already is.
            part.read { step, values, i -> if (step == Path.CUBIC) curve(values, i) }
            move(toX, toY)
        }

        private fun curve(v: FloatArray, i: Int) = path.cubicTo(v[i], v[i + 1], v[i + 2], v[i + 3], v[i + 4], v[i + 5])

        private fun angle(ux: Double, uy: Double, vx: Double, vy: Double): Double {
            val length = sqrt((ux * ux + uy * uy) * (vx * vx + vy * vy))
            val cosine = if (length == 0.0) 1.0 else ((ux * vx + uy * vy) / length).coerceIn(-1.0, 1.0)
            return if (ux * vy - uy * vx < 0) -acos(cosine) else acos(cosine)
        }
    }
}
