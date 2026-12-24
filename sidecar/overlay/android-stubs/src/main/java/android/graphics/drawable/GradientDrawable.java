package android.graphics.drawable;

import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RadialGradient;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.SweepGradient;

/** Overlay of the pinned {@code GradientDrawable} stub: Android's {@code <shape>}, really drawn. */
@android.annotation.Implemented
public class GradientDrawable extends Drawable {
    public static final int RECTANGLE = 0;
    public static final int OVAL = 1;
    public static final int LINE = 2;
    public static final int RING = 3;
    public static final int LINEAR_GRADIENT = 0;
    public static final int RADIAL_GRADIENT = 1;
    public static final int SWEEP_GRADIENT = 2;

    /** Where a gradient starts and ends: the first and the last letters name corners or sides. */
    public enum Orientation {
        TOP_BOTTOM, TR_BL, RIGHT_LEFT, BR_TL, BOTTOM_TOP, BL_TR, LEFT_RIGHT, TL_BR
    }

    private int shape = RECTANGLE;
    private int gradientType = LINEAR_GRADIENT;
    private Orientation orientation = Orientation.TOP_BOTTOM;
    private int[] gradient;
    private float[] gradientStops;
    private float gradientRadius = 0f;
    private ColorStateList solid;
    private int strokeWidth = 0;
    private ColorStateList strokeColor;
    private float dashWidth = 0f;
    private float dashGap = 0f;
    private float radius = 0f;
    private float[] radii;
    private int width = -1;
    private int height = -1;
    private Rect padding;

    public GradientDrawable() {}

    public GradientDrawable(Orientation orientation, int[] colors) {
        this.orientation = orientation != null ? orientation : Orientation.TOP_BOTTOM;
        setColors(colors);
    }

    public Orientation getOrientation() { return orientation; }

    public void setOrientation(Orientation orientation) {
        this.orientation = orientation != null ? orientation : Orientation.TOP_BOTTOM;
        invalidateSelf();
    }

    public void setColors(int[] colors) { setColors(colors, null); }

    public void setColors(int[] colors, float[] offsets) {
        gradient = colors != null ? colors.clone() : null;
        gradientStops = offsets != null ? offsets.clone() : null;
        solid = null;
        invalidateSelf();
    }

    public void setColor(int argb) { setColor(ColorStateList.valueOf(argb)); }

    public void setColor(ColorStateList color) {
        solid = color;
        gradient = null;
        invalidateSelf();
    }

    public ColorStateList getColor() { return solid; }
    public void setStroke(int width, int color) { setStroke(width, color, 0f, 0f); }
    public void setStroke(int width, ColorStateList color) { setStroke(width, color, 0f, 0f); }

    public void setStroke(int width, int color, float dashWidth, float dashGap) {
        setStroke(width, ColorStateList.valueOf(color), dashWidth, dashGap);
    }

    public void setStroke(int width, ColorStateList color, float dashWidth, float dashGap) {
        strokeWidth = Math.max(0, width);
        strokeColor = color;
        this.dashWidth = dashWidth;
        this.dashGap = dashGap;
        invalidateSelf();
    }

    public void setCornerRadius(float radius) {
        this.radius = Math.max(0f, radius);
        radii = null;
        invalidateSelf();
    }

    public float getCornerRadius() { return radius; }

    public void setCornerRadii(float[] radii) {
        this.radii = radii != null && radii.length >= 8 ? radii.clone() : null;
        invalidateSelf();
    }

    public float[] getCornerRadii() { return radii != null ? radii.clone() : null; }

    public void setShape(int shape) {
        this.shape = shape;
        invalidateSelf();
    }

    public int getShape() { return shape; }

    public void setSize(int width, int height) {
        this.width = width;
        this.height = height;
        invalidateSelf();
    }

    public void setGradientType(int gradient) {
        gradientType = gradient;
        invalidateSelf();
    }

    public void setGradientRadius(float radius) {
        gradientRadius = radius;
        invalidateSelf();
    }

    public void setGradientCenter(float x, float y) {}
    public void setPadding(int left, int top, int right, int bottom) { padding = new Rect(left, top, right, bottom); }
    @Override public int getIntrinsicWidth() { return width; }
    @Override public int getIntrinsicHeight() { return height; }

    @Override
    public boolean getPadding(Rect into) {
        if (padding == null) {
            return super.getPadding(into);
        }
        into.set(padding);
        return true;
    }

    @Override
    public boolean isStateful() {
        return super.isStateful() || solid != null && solid.isStateful()
            || strokeColor != null && strokeColor.isStateful();
    }

    private int colorOf(ColorStateList colors) {
        return Color.multiplyAlpha(colors.getColorForState(getState(), colors.getDefaultColor()), getAlpha());
    }

    private Path outline(float inset) {
        RectF box = new RectF(getBounds());
        box.inset(inset, inset);
        Path path = new Path();
        if (box.isEmpty()) {
            return path;
        }
        if (shape == LINE) {
            path.moveTo(box.left, box.centerY());
            path.lineTo(box.right, box.centerY());
        } else if (shape == OVAL || shape == RING) {
            path.addOval(box, Path.Direction.CW);
        } else if (radii != null) {
            path.addRoundRect(box, radii, Path.Direction.CW);
        } else if (radius > 0f) {
            path.addRoundRect(box, radius, radius, Path.Direction.CW);
        } else {
            path.addRect(box, Path.Direction.CW);
        }
        return path;
    }

    @Override
    public Path getDesktopOutline() { return shape == LINE ? null : outline(0f); }

    @Override
    public void draw(Canvas canvas) {
        boolean stroked = strokeWidth > 0 && strokeColor != null;
        // The stroke is centred on the edge, so half of it lies inside, as Android draws it.
        Path path = outline(stroked ? strokeWidth / 2f : 0f);
        if (path.isEmpty()) {
            return;
        }
        if (shape != LINE && (solid != null || gradient != null && gradient.length > 0)) {
            canvas.drawPath(path, fillPaint());
        }
        if (stroked) {
            canvas.drawPath(path, strokePaint());
        }
    }

    private Paint fillPaint() {
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColorFilter(effectiveFilter());
        if (gradient == null || gradient.length == 1) {
            paint.setColor(gradient == null ? colorOf(solid) : Color.multiplyAlpha(gradient[0], getAlpha()));
        } else {
            paint.setColor(getAlpha() << 24);
            paint.setShader(shader());
        }
        return paint;
    }

    private Paint strokePaint() {
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(strokeWidth);
        paint.setColor(colorOf(strokeColor));
        if (dashWidth > 0f) {
            paint.setDashes(new float[] {dashWidth, Math.max(1f, dashGap)});
        }
        return paint;
    }

    private Shader shader() {
        RectF b = new RectF(getBounds());
        if (gradientType == RADIAL_GRADIENT) {
            float size = gradientRadius > 0f ? gradientRadius : Math.min(b.width(), b.height()) / 2f;
            return new RadialGradient(b.centerX(), b.centerY(), Math.max(1f, size), gradient, gradientStops,
                Shader.TileMode.CLAMP);
        }
        if (gradientType == SWEEP_GRADIENT) {
            return new SweepGradient(b.centerX(), b.centerY(), gradient, gradientStops);
        }
        float[] ends = gradientEnds(b);
        return new LinearGradient(ends[0], ends[1], ends[2], ends[3], gradient, gradientStops, Shader.TileMode.CLAMP);
    }

    private float[] gradientEnds(RectF b) {
        switch (orientation) {
            case TOP_BOTTOM: return new float[] {b.left, b.top, b.left, b.bottom};
            case TR_BL: return new float[] {b.right, b.top, b.left, b.bottom};
            case RIGHT_LEFT: return new float[] {b.right, b.top, b.left, b.top};
            case BR_TL: return new float[] {b.right, b.bottom, b.left, b.top};
            case BOTTOM_TOP: return new float[] {b.left, b.bottom, b.left, b.top};
            case BL_TR: return new float[] {b.left, b.bottom, b.right, b.top};
            case LEFT_RIGHT: return new float[] {b.left, b.top, b.right, b.top};
            default: return new float[] {b.left, b.top, b.right, b.bottom};
        }
    }
}
