package android.graphics.drawable;

import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Shader;
import java.util.ArrayList;
import java.util.List;

/** Android's {@code <vector>} icons. Built by {@code android.content.res.DrawableInflater}. */
@android.annotation.Implemented
public class VectorDrawable extends Drawable {
    /** One {@code <path>} (or {@code <clip-path>}) with the transform of the groups around it. */
    public static final class Shape {
        public Path path = new Path();
        public boolean clip = false;
        public int fillColor = Color.TRANSPARENT;
        public Shader fillShader;
        public int strokeColor = Color.TRANSPARENT;
        public float strokeWidth = 0f;
        public float fillAlpha = 1f;
        public float strokeAlpha = 1f;
        public Paint.Cap cap = Paint.Cap.BUTT;
        public Paint.Join join = Paint.Join.MITER;
        /** How many of the shapes that follow a clip it applies to. */
        public int clipped = 0;
    }

    private final int width;
    private final int height;
    private final float viewportWidth;
    private final float viewportHeight;
    private final float baseAlpha;
    private final List<Shape> shapes;

    /** Sizes in pixels; the viewport is the coordinate space of {@code shapes}. */
    public VectorDrawable(int width, int height, float viewportWidth, float viewportHeight, float alpha,
            List<Shape> shapes) {
        this.width = width;
        this.height = height;
        this.viewportWidth = viewportWidth > 0f ? viewportWidth : 1f;
        this.viewportHeight = viewportHeight > 0f ? viewportHeight : 1f;
        this.baseAlpha = alpha;
        this.shapes = new ArrayList<>(shapes);
    }

    @Override public int getIntrinsicWidth() { return width; }
    @Override public int getIntrinsicHeight() { return height; }

    @Override
    public void draw(Canvas canvas) {
        if (getBounds().isEmpty()) {
            return;
        }
        int saved = canvas.save();
        canvas.translate(getBounds().left, getBounds().top);
        canvas.scale(getBounds().width() / viewportWidth, getBounds().height() / viewportHeight);
        drawFrom(canvas, 0, shapes.size());
        canvas.restoreToCount(saved);
    }

    private void drawFrom(Canvas canvas, int from, int to) {
        for (int i = from; i < to; i++) {
            Shape shape = shapes.get(i);
            if (!shape.clip) {
                drawShape(canvas, shape);
                continue;
            }
            int saved = canvas.save();
            canvas.clipPath(shape.path);
            int end = Math.min(to, i + 1 + shape.clipped);
            drawFrom(canvas, i + 1, end);
            canvas.restoreToCount(saved);
            i = end - 1;
        }
    }

    private void drawShape(Canvas canvas, Shape shape) {
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColorFilter(effectiveFilter());
        if (Color.alpha(shape.fillColor) != 0 || shape.fillShader != null) {
            paint.setColor(faded(shape.fillShader != null ? Color.BLACK : shape.fillColor, shape.fillAlpha));
            paint.setShader(shape.fillShader);
            canvas.drawPath(shape.path, paint);
        }
        if (Color.alpha(shape.strokeColor) != 0 && shape.strokeWidth > 0f) {
            paint.setShader(null);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(shape.strokeWidth);
            paint.setStrokeCap(shape.cap);
            paint.setStrokeJoin(shape.join);
            paint.setColor(faded(shape.strokeColor, shape.strokeAlpha));
            canvas.drawPath(shape.path, paint);
        }
    }

    private int faded(int color, float alpha) {
        return Color.multiplyAlpha(color, Math.round(getAlpha() * alpha * baseAlpha));
    }

    /** The transform of a {@code <group>}. Desktop helper for the inflater. */
    public static Matrix groupMatrix(float pivotX, float pivotY, float rotation, float[] scaleAndMove) {
        Matrix matrix = new Matrix();
        matrix.postTranslate(-pivotX, -pivotY);
        matrix.postScale(scaleAndMove[0], scaleAndMove[1]);
        matrix.postRotate(rotation);
        matrix.postTranslate(scaleAndMove[2] + pivotX, scaleAndMove[3] + pivotY);
        return matrix;
    }
}
