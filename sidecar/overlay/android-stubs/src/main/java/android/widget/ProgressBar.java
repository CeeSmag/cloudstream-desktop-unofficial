package android.widget;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.content.res.DesktopTheme;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;
import android.view.DesktopTicker;
import android.view.View;

/** Overlay of the pinned {@code ProgressBar} stub: Material's turning circle, or a bar. */
@android.annotation.Implemented
public class ProgressBar extends View {
    /** One turn of the circle: an arc that grows and shrinks. */
    private static final long TURN_MILLIS = 1333L;

    private final boolean horizontal;
    private final float dp;
    private float size = 48f;
    private int progress = 0;
    private int secondaryProgress = 0;
    private int min = 0;
    private int max = 100;
    private boolean indeterminate;
    private ColorStateList progressTint;
    private ColorStateList trackTint;
    private ColorStateList turningTint;
    private Drawable progressDrawable;
    private DesktopTicker turning;

    public ProgressBar() {
        this(null);
    }

    public ProgressBar(Context context) {
        this(context, null);
    }

    public ProgressBar(Context context, AttributeSet attrs) {
        this(context, attrs, styleOf(attrs, context));
    }

    public ProgressBar(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
        dp = getResources().getDisplayMetrics().density;
        horizontal = defStyleAttr == android.R.attr.progressBarStyleHorizontal || this instanceof SeekBar;
        indeterminate = !horizontal;
        if (defStyleAttr == android.R.attr.progressBarStyleSmall) {
            size = 16f;
        } else if (defStyleAttr == android.R.attr.progressBarStyleLarge) {
            size = 76f;
        }
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            read(values);
        }
    }

    public ProgressBar(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this(context, attrs, defStyleAttr);
    }

    /** A layout says {@code style="?android:attr/progressBarStyleHorizontal"} or names the style itself. */
    private static int styleOf(AttributeSet attrs, Context context) {
        int style = DesktopAttributes.Companion.styleOf(attrs);
        if (style == 0x0103001f || style == 0x01030078 || style == 0x01030228) {
            return android.R.attr.progressBarStyleHorizontal;
        }
        return style != 0 ? style : android.R.attr.progressBarStyle;
    }

    private void read(DesktopAttributes values) {
        Integer top = values.number("max");
        max = top != null ? top : 100;
        Integer least = values.number("min");
        min = least != null ? least : 0;
        Integer now = values.number("progress");
        progress = now != null ? now : min;
        Boolean open = values.flag("indeterminate");
        indeterminate = !horizontal || open != null && open;
        progressTint = values.colors("progressTint");
        trackTint = values.colors("progressBackgroundTint");
        turningTint = values.colors("indeterminateTint");
    }

    public synchronized int getProgress() { return progress; }
    public synchronized void setProgress(int progress) { setProgress(progress, false); }

    public void setProgress(int progress, boolean animate) {
        int within = Math.max(min, Math.min(max, progress));
        if (this.progress != within) {
            this.progress = within;
            onProgressChanged(false);
            invalidate();
        }
    }

    /** For the slider: the progress is another one now. */
    void onProgressChanged(boolean fromUser) {}
    public synchronized int getMax() { return max; }

    public synchronized void setMax(int max) {
        this.max = Math.max(min, max);
        progress = Math.min(progress, this.max);
        invalidate();
    }

    public int getMin() { return min; }

    public void setMin(int min) {
        this.min = min;
        progress = Math.max(progress, min);
        invalidate();
    }

    public final void incrementProgressBy(int diff) { setProgress(progress + diff); }
    public int getSecondaryProgress() { return secondaryProgress; }

    public void setSecondaryProgress(int secondaryProgress) {
        this.secondaryProgress = secondaryProgress;
        invalidate();
    }

    public boolean isIndeterminate() { return indeterminate; }

    public void setIndeterminate(boolean indeterminate) {
        // The circle style only knows how to turn, as on Android.
        this.indeterminate = indeterminate || !horizontal;
        invalidate();
    }

    public void setProgressTintList(ColorStateList tint) {
        progressTint = tint;
        invalidate();
    }

    public ColorStateList getProgressTintList() { return progressTint; }

    public void setProgressBackgroundTintList(ColorStateList tint) {
        trackTint = tint;
        invalidate();
    }

    public void setIndeterminateTintList(ColorStateList tint) {
        turningTint = tint;
        invalidate();
    }

    public ColorStateList getIndeterminateTintList() { return turningTint; }

    public void setProgressDrawable(Drawable d) {
        progressDrawable = d;
        invalidate();
    }

    public Drawable getProgressDrawable() { return progressDrawable; }
    public void setIndeterminateDrawable(Drawable d) {}
    public Drawable getIndeterminateDrawable() { return null; }

    protected final float fraction() { return max <= min ? 0f : (float) (progress - min) / (max - min); }
    protected final int colorOf(ColorStateList tint, int own) { return tint != null ? tint.getDefaultColor() : own; }
    protected final int progressColor() { return colorOf(progressTint, DesktopTheme.PRIMARY); }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        float wide = horizontal ? 48f : size;
        float tall = horizontal ? 16f : size;
        int width = Math.max(Math.round(wide * dp) + mPaddingLeft + mPaddingRight, getSuggestedMinimumWidth());
        int height = Math.max(Math.round(tall * dp) + mPaddingTop + mPaddingBottom, getSuggestedMinimumHeight());
        setMeasuredDimension(resolveSize(width, widthMeasureSpec), resolveSize(height, heightMeasureSpec));
    }

    @Override
    protected void onDraw(Canvas canvas) {
        RectF room = new RectF(mPaddingLeft, mPaddingTop, getWidth() - mPaddingRight, getHeight() - mPaddingBottom);
        if (indeterminate) {
            keepTurning();
        }
        if (horizontal) {
            drawBar(canvas, room);
        } else {
            drawCircle(canvas, room);
        }
    }

    /** Asks for the next picture for as long as this is seen. */
    private void keepTurning() {
        if (turning == null) {
            turning = DesktopTicker.start(TURN_MILLIS, done -> {
                if (done >= 1f) {
                    turning = null;
                }
                if (isAttachedToWindow() && isShown()) {
                    invalidate();
                }
            });
        }
    }

    private void drawCircle(Canvas canvas, RectF room) {
        float side = Math.min(room.width(), room.height());
        float stroke = side * 4f / 48f;
        float radius = side * 18f / 48f;
        RectF ring = new RectF(room.centerX() - radius, room.centerY() - radius, room.centerX() + radius, room.centerY() + radius);
        long now = android.os.SystemClock.uptimeMillis();
        float turn = (now % TURN_MILLIS) / (float) TURN_MILLIS;
        float head = ease(Math.min(1f, turn * 2f));
        float tail = ease(Math.max(0f, turn * 2f - 1f));
        float base = (now / (float) TURN_MILLIS) * 270f % 360f + (now % 4444L) / 4444f * 360f;
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(stroke);
        paint.setStrokeCap(Paint.Cap.SQUARE);
        paint.setColor(colorOf(turningTint, DesktopTheme.PRIMARY));
        canvas.drawArc(ring, base + tail * 270f, Math.max(8f, (head - tail) * 270f), false, paint);
    }

    private static float ease(float x) { return x * x * (3f - 2f * x); }

    private void drawBar(Canvas canvas, RectF room) {
        if (progressDrawable != null && !indeterminate) {
            progressDrawable.setLevel(Math.round(fraction() * 10000f));
            progressDrawable.setBounds((int) room.left, (int) room.top, (int) room.right, (int) room.bottom);
            progressDrawable.draw(canvas);
            return;
        }
        float half = 2f * dp;
        float middle = room.centerY();
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColor(colorOf(trackTint, Color.multiplyAlpha(progressColor(), 77)));
        canvas.drawRect(room.left, middle - half, room.right, middle + half, paint);
        paint.setColor(indeterminate ? colorOf(turningTint, DesktopTheme.PRIMARY) : progressColor());
        float from = room.left;
        float to = room.left + room.width() * fraction();
        if (indeterminate) {
            float turn = (android.os.SystemClock.uptimeMillis() % 2000L) / 2000f;
            from = room.left + room.width() * Math.max(0f, turn * 1.6f - 0.6f);
            to = room.left + room.width() * Math.min(1f, turn * 1.6f);
        }
        canvas.drawRect(from, middle - half, to, middle + half, paint);
    }
}
