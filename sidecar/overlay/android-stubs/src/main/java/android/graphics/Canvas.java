package android.graphics;

import java.util.ArrayList;
import java.util.List;

/**
 * Overlay of the pinned {@code Canvas} stub: hands every call to the host's {@link DesktopCanvas}.
 * A canvas made by a plugin (over its own bitmap) has none and draws nothing.
 */
@android.annotation.Implemented
public class Canvas {
    private final DesktopCanvas target;
    /** Saved states; Android counts the first one too. */
    private int saveCount = 1;
    private final List<Matrix> matrices = new ArrayList<>();
    private Matrix matrix = new Matrix();

    public Canvas() {
        this((DesktopCanvas) null);
    }

    /** Android draws into the bitmap; the desktop does not, so the bitmap is not kept. */
    public Canvas(Bitmap bitmap) {
        this((DesktopCanvas) null);
    }

    public Canvas(DesktopCanvas target) {
        this.target = target;
    }

    /** Returns the number to give {@link #restoreToCount} to undo this save, as Android does. */
    public int save() {
        if (target != null) {
            target.save();
        }
        return pushState();
    }

    private int pushState() {
        matrices.add(new Matrix(matrix));
        return saveCount++;
    }

    public int saveLayerAlpha(float left, float top, float right, float bottom, int alpha) {
        if (target != null) {
            target.saveLayerAlpha(left, top, right, bottom, alpha / 255f);
        }
        return pushState();
    }

    public int saveLayerAlpha(RectF bounds, int alpha) {
        return saveLayerAlpha(bounds.left, bounds.top, bounds.right, bounds.bottom, alpha);
    }

    public void restore() {
        if (saveCount <= 1) {
            return;
        }
        saveCount--;
        matrix = matrices.remove(matrices.size() - 1);
        if (target != null) {
            target.restore();
        }
    }

    public void restoreToCount(int count) {
        while (saveCount > Math.max(1, count)) {
            restore();
        }
    }

    public int getSaveCount() { return saveCount; }

    public void concat(Matrix added) {
        if (added == null || added.isIdentity()) {
            return;
        }
        matrix.preConcat(added);
        if (target != null) {
            target.concat(added);
        }
    }

    public void translate(float dx, float dy) {
        Matrix move = new Matrix();
        move.setTranslate(dx, dy);
        concat(move);
    }

    public void scale(float sx, float sy) { scale(sx, sy, 0f, 0f); }

    public final void scale(float sx, float sy, float px, float py) {
        Matrix size = new Matrix();
        size.setScale(sx, sy, px, py);
        concat(size);
    }

    public void rotate(float degrees) { rotate(degrees, 0f, 0f); }

    public final void rotate(float degrees, float px, float py) {
        Matrix turn = new Matrix();
        turn.setRotate(degrees, px, py);
        concat(turn);
    }

    public final Matrix getMatrix() { return new Matrix(matrix); }

    public boolean clipRect(float left, float top, float right, float bottom) {
        if (target != null) {
            target.clipRect(left, top, right, bottom);
        }
        return left < right && top < bottom;
    }

    public boolean clipRect(int left, int top, int right, int bottom) {
        return clipRect((float) left, (float) top, (float) right, (float) bottom);
    }

    public boolean clipRect(Rect rect) { return clipRect(rect.left, rect.top, rect.right, rect.bottom); }
    public boolean clipRect(RectF rect) { return clipRect(rect.left, rect.top, rect.right, rect.bottom); }

    public boolean clipPath(Path path) {
        if (target != null) {
            target.clipPath(path);
        }
        return !path.isEmpty();
    }

    public void drawColor(int color) {
        if (target != null) {
            target.drawColor(color);
        }
    }

    public void drawPath(Path path, Paint paint) {
        if (target != null && path != null && paint != null) {
            target.drawPath(path, paint);
        }
    }

    public void drawRect(float left, float top, float right, float bottom, Paint paint) {
        Path path = new Path();
        path.addRect(left, top, right, bottom, Path.Direction.CW);
        drawPath(path, paint);
    }

    public void drawRect(RectF rect, Paint paint) { drawRect(rect.left, rect.top, rect.right, rect.bottom, paint); }
    public void drawRect(Rect rect, Paint paint) { drawRect(rect.left, rect.top, rect.right, rect.bottom, paint); }

    public void drawRoundRect(RectF rect, float rx, float ry, Paint paint) {
        Path path = new Path();
        path.addRoundRect(rect, rx, ry, Path.Direction.CW);
        drawPath(path, paint);
    }

    public void drawRoundRect(float left, float top, float right, float bottom, float rx, float ry, Paint paint) {
        drawRoundRect(new RectF(left, top, right, bottom), rx, ry, paint);
    }

    public void drawOval(RectF oval, Paint paint) {
        Path path = new Path();
        path.addOval(oval, Path.Direction.CW);
        drawPath(path, paint);
    }

    public void drawCircle(float cx, float cy, float radius, Paint paint) {
        drawOval(new RectF(cx - radius, cy - radius, cx + radius, cy + radius), paint);
    }

    public void drawArc(RectF oval, float startAngle, float sweepAngle, boolean useCenter, Paint paint) {
        Path path = new Path();
        if (useCenter) {
            path.moveTo(oval.centerX(), oval.centerY());
        }
        path.arcTo(oval, startAngle, sweepAngle, !useCenter);
        if (useCenter) {
            path.close();
        }
        drawPath(path, paint);
    }

    /** A line is always drawn as a stroke, whatever the paint's style. */
    public void drawLine(float startX, float startY, float stopX, float stopY, Paint paint) {
        Path path = new Path();
        path.moveTo(startX, startY);
        path.lineTo(stopX, stopY);
        Paint stroke = new Paint(paint);
        stroke.setStyle(Paint.Style.STROKE);
        drawPath(path, stroke);
    }

    public void drawBitmap(Bitmap bitmap, float left, float top, Paint paint) {
        drawBitmap(bitmap, null, new RectF(left, top, left + bitmap.getWidth(), top + bitmap.getHeight()), paint);
    }

    /** {@code src} is not used: no plugin screen draws a part of a bitmap. */
    public void drawBitmap(Bitmap bitmap, Rect src, RectF dst, Paint paint) {
        if (target != null && bitmap != null && !bitmap.isRecycled()) {
            target.drawBitmap(bitmap, dst, paint);
        }
    }

    public void drawBitmap(Bitmap bitmap, Rect src, Rect dst, Paint paint) {
        drawBitmap(bitmap, src, new RectF(dst), paint);
    }

    /** {@code y} is the baseline, as on Android. */
    public void drawText(String text, float x, float y, Paint paint) {
        if (target == null || text == null || text.isEmpty()) {
            return;
        }
        DesktopTextLayout layout = paint.layoutOneLine(text);
        float shift = paint.getTextAlign() == Paint.Align.CENTER ? layout.getWidth() / 2f
            : paint.getTextAlign() == Paint.Align.RIGHT ? layout.getWidth() : 0f;
        target.drawText(layout, x - shift, y - layout.getBaseline());
    }

    /** Text laid out before, its top left corner at {@code x}, {@code y}. Desktop only. */
    public void drawLayout(DesktopTextLayout layout, float x, float y) {
        if (target != null) {
            target.drawText(layout, x, y);
        }
    }

    /** Desktop only. */
    public void drawShadow(Path outline, float elevation, float alpha) {
        if (target != null) {
            target.drawShadow(outline, elevation, alpha);
        }
    }
}
