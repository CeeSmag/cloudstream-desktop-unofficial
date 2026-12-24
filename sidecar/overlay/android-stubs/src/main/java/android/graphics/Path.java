package android.graphics;

import java.util.Arrays;

/**
 * Overlay of the pinned {@code Path} stub: keeps the outline a plugin builds, so custom drawables
 * (hearts, check marks, icons) are drawn instead of lost.
 */
@android.annotation.Implemented
public class Path {
    public enum Direction { CW, CCW }

    public enum FillType { WINDING, EVEN_ODD, INVERSE_WINDING, INVERSE_EVEN_ODD }

    /** Steps of an outline; the number is how many values it takes. */
    public static final byte MOVE = 0;
    public static final byte LINE = 1;
    public static final byte QUAD = 2;
    public static final byte CUBIC = 3;
    public static final byte CLOSE = 4;
    private static final int[] VALUES = {2, 2, 4, 6, 0};
    /** How far the control points of a quarter circle are out, for a radius of 1. */
    private static final float CIRCLE = 0.5522848f;

    private byte[] steps = new byte[16];
    private float[] values = new float[64];
    private int stepCount = 0;
    private int valueCount = 0;
    private float startX = 0f;
    private float startY = 0f;
    private FillType fillType = FillType.WINDING;

    public Path() {}

    public Path(Path src) {
        set(src);
    }

    public void set(Path src) {
        if (src == null) {
            reset();
            return;
        }
        steps = src.steps.clone();
        values = src.values.clone();
        stepCount = src.stepCount;
        valueCount = src.valueCount;
        startX = src.startX;
        startY = src.startY;
        fillType = src.fillType;
    }

    /** What reads an outline: the host's canvas. Desktop only. */
    public interface Reader {
        void step(byte step, float[] values, int from);
    }

    public void read(Reader reader) {
        int at = 0;
        for (int i = 0; i < stepCount; i++) {
            reader.step(steps[i], values, at);
            at += VALUES[steps[i]];
        }
    }

    public void reset() {
        stepCount = 0;
        valueCount = 0;
        startX = 0f;
        startY = 0f;
    }

    public void rewind() { reset(); }
    public boolean isEmpty() { return stepCount == 0; }
    public FillType getFillType() { return fillType; }

    public void setFillType(FillType fillType) {
        this.fillType = fillType != null ? fillType : FillType.WINDING;
    }

    private void add(byte step, float... added) {
        if (stepCount == steps.length) {
            steps = Arrays.copyOf(steps, steps.length * 2);
        }
        if (valueCount + added.length > values.length) {
            values = Arrays.copyOf(values, values.length * 2);
        }
        steps[stepCount++] = step;
        System.arraycopy(added, 0, values, valueCount, added.length);
        valueCount += added.length;
    }

    /** A line or curve without a start begins where the last closed outline did, or at 0,0. */
    private void ensureStarted() {
        if (stepCount == 0 || steps[stepCount - 1] == CLOSE) {
            moveTo(startX, startY);
        }
    }

    private float lastX() { return valueCount >= 2 && steps[stepCount - 1] != CLOSE ? values[valueCount - 2] : startX; }
    private float lastY() { return valueCount >= 2 && steps[stepCount - 1] != CLOSE ? values[valueCount - 1] : startY; }

    public void moveTo(float x, float y) {
        startX = x;
        startY = y;
        add(MOVE, x, y);
    }

    public void rMoveTo(float dx, float dy) {
        if (stepCount == 0) {
            moveTo(dx, dy);
        } else {
            moveTo(lastX() + dx, lastY() + dy);
        }
    }

    public void lineTo(float x, float y) {
        ensureStarted();
        add(LINE, x, y);
    }

    public void rLineTo(float dx, float dy) {
        ensureStarted();
        lineTo(lastX() + dx, lastY() + dy);
    }

    public void quadTo(float x1, float y1, float x2, float y2) {
        ensureStarted();
        add(QUAD, x1, y1, x2, y2);
    }

    public void rQuadTo(float dx1, float dy1, float dx2, float dy2) {
        ensureStarted();
        float x = lastX();
        float y = lastY();
        quadTo(x + dx1, y + dy1, x + dx2, y + dy2);
    }

    public void cubicTo(float x1, float y1, float x2, float y2, float x3, float y3) {
        ensureStarted();
        add(CUBIC, x1, y1, x2, y2, x3, y3);
    }

    public void rCubicTo(float x1, float y1, float x2, float y2, float x3, float y3) {
        ensureStarted();
        float x = lastX();
        float y = lastY();
        cubicTo(x + x1, y + y1, x + x2, y + y2, x + x3, y + y3);
    }

    public void close() {
        if (stepCount > 0 && steps[stepCount - 1] != CLOSE) {
            add(CLOSE);
        }
    }

    public void addRect(float left, float top, float right, float bottom, Direction dir) {
        moveTo(left, top);
        if (dir == Direction.CCW) {
            lineTo(left, bottom);
            lineTo(right, bottom);
            lineTo(right, top);
        } else {
            lineTo(right, top);
            lineTo(right, bottom);
            lineTo(left, bottom);
        }
        close();
    }

    public void addRect(RectF rect, Direction dir) {
        addRect(rect.left, rect.top, rect.right, rect.bottom, dir);
    }

    public void addCircle(float x, float y, float radius, Direction dir) {
        addOval(new RectF(x - radius, y - radius, x + radius, y + radius), dir);
    }

    public void addOval(RectF oval, Direction dir) {
        float rx = oval.width() / 2f;
        float ry = oval.height() / 2f;
        addRoundRect(oval, new float[] {rx, ry, rx, ry, rx, ry, rx, ry}, dir);
    }

    public void addOval(float left, float top, float right, float bottom, Direction dir) {
        addOval(new RectF(left, top, right, bottom), dir);
    }

    public void addRoundRect(RectF rect, float rx, float ry, Direction dir) {
        addRoundRect(rect, new float[] {rx, ry, rx, ry, rx, ry, rx, ry}, dir);
    }

    public void addRoundRect(float left, float top, float right, float bottom, float rx, float ry, Direction dir) {
        addRoundRect(new RectF(left, top, right, bottom), rx, ry, dir);
    }

    /** {@code radii}: x and y radius of the top left, top right, bottom right and bottom left corner. */
    public void addRoundRect(RectF rect, float[] radii, Direction dir) {
        float[] r = fittingRadii(rect, radii);
        float l = rect.left;
        float t = rect.top;
        float rt = rect.right;
        float b = rect.bottom;
        moveTo(l + r[0], t);
        lineTo(rt - r[2], t);
        corner(rt - r[2] + r[2] * CIRCLE, t, rt, t + r[3] - r[3] * CIRCLE, rt, t + r[3], r[2] + r[3]);
        lineTo(rt, b - r[5]);
        corner(rt, b - r[5] + r[5] * CIRCLE, rt - r[4] + r[4] * CIRCLE, b, rt - r[4], b, r[4] + r[5]);
        lineTo(l + r[6], b);
        corner(l + r[6] - r[6] * CIRCLE, b, l, b - r[7] + r[7] * CIRCLE, l, b - r[7], r[6] + r[7]);
        lineTo(l, t + r[1]);
        corner(l, t + r[1] - r[1] * CIRCLE, l + r[0] - r[0] * CIRCLE, t, l + r[0], t, r[0] + r[1]);
        close();
    }

    private void corner(float x1, float y1, float x2, float y2, float x3, float y3, float size) {
        if (size > 0f) {
            cubicTo(x1, y1, x2, y2, x3, y3);
        }
    }

    /** Radii that do not fit a side are made smaller together, as Skia does. */
    private static float[] fittingRadii(RectF rect, float[] radii) {
        float[] r = new float[8];
        for (int i = 0; i < 8; i++) {
            r[i] = Math.max(0f, radii[i]);
        }
        float w = Math.max(0f, rect.width());
        float h = Math.max(0f, rect.height());
        float scale = 1f;
        scale = Math.min(scale, fit(w, r[0] + r[2]));
        scale = Math.min(scale, fit(h, r[3] + r[5]));
        scale = Math.min(scale, fit(w, r[4] + r[6]));
        scale = Math.min(scale, fit(h, r[7] + r[1]));
        for (int i = 0; i < 8; i++) {
            r[i] *= scale;
        }
        return r;
    }

    private static float fit(float side, float needed) {
        return needed > side && needed > 0f ? side / needed : 1f;
    }

    public void arcTo(RectF oval, float startAngle, float sweepAngle, boolean forceMoveTo) {
        int parts = Math.max(1, (int) Math.ceil(Math.abs(sweepAngle) / 90f));
        double step = Math.toRadians(sweepAngle) / parts;
        double angle = Math.toRadians(startAngle);
        float rx = oval.width() / 2f;
        float ry = oval.height() / 2f;
        float x = oval.centerX() + (float) Math.cos(angle) * rx;
        float y = oval.centerY() + (float) Math.sin(angle) * ry;
        if (forceMoveTo || stepCount == 0) {
            moveTo(x, y);
        } else {
            lineTo(x, y);
        }
        double k = 4.0 / 3.0 * Math.tan(step / 4);
        for (int i = 0; i < parts; i++) {
            double next = angle + step;
            float x1 = oval.centerX() + (float) (Math.cos(angle) - k * Math.sin(angle)) * rx;
            float y1 = oval.centerY() + (float) (Math.sin(angle) + k * Math.cos(angle)) * ry;
            float x2 = oval.centerX() + (float) (Math.cos(next) + k * Math.sin(next)) * rx;
            float y2 = oval.centerY() + (float) (Math.sin(next) - k * Math.cos(next)) * ry;
            cubicTo(x1, y1, x2, y2, oval.centerX() + (float) Math.cos(next) * rx,
                oval.centerY() + (float) Math.sin(next) * ry);
            angle = next;
        }
    }

    public void arcTo(RectF oval, float startAngle, float sweepAngle) {
        arcTo(oval, startAngle, sweepAngle, false);
    }

    public void addArc(RectF oval, float startAngle, float sweepAngle) {
        arcTo(oval, startAngle, sweepAngle, true);
    }

    public void addPath(Path src) {
        addPath(src, 0f, 0f);
    }

    public void addPath(Path src, float dx, float dy) {
        Path copy = new Path(src);
        for (int i = 0; i < copy.valueCount; i++) {
            copy.values[i] += i % 2 == 0 ? dx : dy;
        }
        copy.read((step, from, at) -> {
            if (step == MOVE) {
                moveTo(from[at], from[at + 1]);
            } else {
                add(step, Arrays.copyOfRange(from, at, at + VALUES[step]));
            }
        });
    }

    public void transform(Matrix matrix) {
        if (matrix == null) {
            return;
        }
        float[] mapped = Arrays.copyOf(values, valueCount);
        matrix.mapPoints(mapped);
        System.arraycopy(mapped, 0, values, 0, valueCount);
        float[] start = {startX, startY};
        matrix.mapPoints(start);
        startX = start[0];
        startY = start[1];
    }

    public void transform(Matrix matrix, Path dst) {
        if (dst == null) {
            transform(matrix);
        } else {
            dst.set(this);
            dst.transform(matrix);
        }
    }

    public void offset(float dx, float dy) {
        Matrix move = new Matrix();
        move.setTranslate(dx, dy);
        transform(move);
    }

    /** The box around every point, control points included. */
    public void computeBounds(RectF bounds, boolean exact) {
        if (valueCount == 0) {
            bounds.setEmpty();
            return;
        }
        bounds.set(values[0], values[1], values[0], values[1]);
        for (int i = 2; i + 1 < valueCount; i += 2) {
            bounds.set(Math.min(bounds.left, values[i]), Math.min(bounds.top, values[i + 1]),
                Math.max(bounds.right, values[i]), Math.max(bounds.bottom, values[i + 1]));
        }
    }
}
