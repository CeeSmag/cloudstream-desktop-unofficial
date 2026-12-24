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

/** Overlay of the pinned {@code Switch} stub: Material's track and sliding thumb, drawn at their sizes. */
@android.annotation.Implemented
public class Switch extends CompoundButton {
    private static final long SLIDE_MILLIS = 150L;
    private static final float WIDTH = 47f;
    private static final float HEIGHT = 27f;
    private static final float THUMB = 20f;

    private ColorStateList thumbTint;
    private ColorStateList trackTint;
    private Drawable thumbDrawable;
    private Drawable trackDrawable;
    private int padding = 0;
    /** Where the thumb is: 0 off, 1 on. */
    private float position = 0f;
    private DesktopTicker slide;

    public Switch() {
        this(null);
    }

    public Switch(Context context) {
        this(context, null);
    }

    public Switch(Context context, AttributeSet attrs) {
        super(context, attrs);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            thumbTint = values.colors("thumbTint");
            trackTint = values.colors("trackTint");
            Integer room = values.size("switchPadding");
            padding = room != null ? room : 0;
            thumbDrawable = values.drawable("thumb");
            trackDrawable = values.drawable("track");
        }
        position = isChecked() ? 1f : 0f;
    }

    public Switch(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public Switch(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this(context, attrs);
    }

    public void setThumbTintList(ColorStateList tint) {
        thumbTint = tint;
        invalidate();
    }

    public ColorStateList getThumbTintList() { return thumbTint; }

    public void setTrackTintList(ColorStateList tint) {
        trackTint = tint;
        invalidate();
    }

    public ColorStateList getTrackTintList() { return trackTint; }

    public void setThumbDrawable(Drawable thumb) {
        thumbDrawable = thumb;
        requestLayout();
    }

    public void setTrackDrawable(Drawable track) {
        trackDrawable = track;
        requestLayout();
    }

    public void setSwitchPadding(int pixels) {
        padding = pixels;
        requestLayout();
    }

    public void setSwitchMinWidth(int pixels) {}
    public void setShowText(boolean showText) {}
    public void setTextOn(CharSequence textOn) {}
    public void setTextOff(CharSequence textOff) {}

    private float density() { return getResources().getDisplayMetrics().density; }
    protected float widthDp() { return WIDTH; }
    protected float heightDp() { return HEIGHT; }
    private int switchWidth() { return Math.round(widthDp() * density()); }

    @Override
    public void setChecked(boolean checked) {
        super.setChecked(checked);
        float target = isChecked() ? 1f : 0f;
        if (slide != null) {
            slide.stop();
        }
        if (!isAttachedToWindow() || position == target) {
            position = target;
            return;
        }
        float from = position;
        slide = DesktopTicker.start(SLIDE_MILLIS, done -> {
            position = from + (target - from) * done;
            invalidate();
        });
    }

    /** The switch is at the end, the text before it. */
    @Override
    public int getCompoundPaddingRight() {
        return super.getCompoundPaddingRight() + switchWidth() + (getText().length() > 0 ? padding : 0);
    }

    @Override
    protected int getSuggestedMinimumHeight() {
        return Math.max(super.getSuggestedMinimumHeight(), Math.round(heightDp() * density()));
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        float dp = density();
        float left = getWidth() - mPaddingRight - widthDp() * dp;
        float middle = mPaddingTop + (getHeight() - mPaddingTop - mPaddingBottom) / 2f;
        float half = heightDp() * dp / 2f;
        drawSwitch(canvas, new RectF(left, middle - half, left + widthDp() * dp, middle + half), position, dp);
    }

    /** The track and the thumb in {@code box}; {@code position} is 0 when off and 1 when on. */
    protected void drawSwitch(Canvas canvas, RectF box, float position, float dp) {
        float middle = box.centerY();
        RectF track = new RectF(box.left + 6.5f * dp, middle - 7f * dp, box.right - 6.5f * dp, middle + 7f * dp);
        drawPart(canvas, trackDrawable, track, trackColor(), 0f);
        float x = box.left + 13.5f * dp + position * THUMB * dp;
        float half = THUMB * dp / 2f;
        drawPart(canvas, thumbDrawable, new RectF(x - half, middle - half, x + half, middle + half), thumbColor(), dp);
    }

    private void drawPart(Canvas canvas, Drawable own, RectF box, int color, float lift) {
        if (own != null) {
            own.setState(getDrawableState());
            own.setBounds(Math.round(box.left), Math.round(box.top), Math.round(box.right), Math.round(box.bottom));
            own.draw(canvas);
            return;
        }
        float round = box.height() / 2f;
        if (lift > 0f) {
            android.graphics.Path outline = new android.graphics.Path();
            outline.addOval(box, android.graphics.Path.Direction.CW);
            canvas.drawShadow(outline, lift, 1f);
        }
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColor(color);
        canvas.drawRoundRect(box, round, round, paint);
    }

    private int colorOf(ColorStateList tint, int on, int off) {
        if (tint != null) {
            return tint.getColorForState(getDrawableState(), tint.getDefaultColor());
        }
        return isChecked() ? on : off;
    }

    private int thumbColor() {
        int color = colorOf(thumbTint, DesktopTheme.PRIMARY, DesktopTheme.SWITCH_THUMB_OFF);
        return isEnabled() ? color : 0xFF424242;
    }

    /** Android draws the track at 30 % of its colour, whichever that is. */
    private int trackColor() {
        int color = Color.multiplyAlpha(colorOf(trackTint, DesktopTheme.PRIMARY, DesktopTheme.TEXT), 77);
        return isEnabled() ? color : Color.multiplyAlpha(color, 85);
    }
}
