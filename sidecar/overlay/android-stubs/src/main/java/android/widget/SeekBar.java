package android.widget;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.util.AttributeSet;
import android.view.KeyEvent;
import android.view.MotionEvent;

/** Material's slider: a line and a round handle that is dragged. */
@android.annotation.Implemented
public class SeekBar extends ProgressBar {
    public interface OnSeekBarChangeListener {
        void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser);

        void onStartTrackingTouch(SeekBar seekBar);

        void onStopTrackingTouch(SeekBar seekBar);
    }

    private OnSeekBarChangeListener listener;
    private ColorStateList thumbTint;
    private boolean byViewer = false;

    public SeekBar(Context context) {
        this(context, null);
    }

    public SeekBar(Context context, AttributeSet attrs) {
        super(context, attrs, android.R.attr.progressBarStyleHorizontal);
        setFocusable(true);
        int side = Math.round(16 * getResources().getDisplayMetrics().density);
        if (attrs == null) {
            setPadding(side, 0, side, 0);
        } else if (mPaddingLeft == 0 && mPaddingRight == 0) {
            setPadding(side, mPaddingTop, side, mPaddingBottom);
        }
    }

    public SeekBar(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public void setOnSeekBarChangeListener(OnSeekBarChangeListener l) { listener = l; }

    public void setThumbTintList(ColorStateList tint) {
        thumbTint = tint;
        invalidate();
    }

    @Override
    void onProgressChanged(boolean fromUser) {
        if (listener != null) {
            listener.onProgressChanged(this, getProgress(), byViewer);
        }
    }

    private void chosen(int progress) {
        byViewer = true;
        setProgress(progress);
        byViewer = false;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (!isEnabled()) {
            return false;
        }
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            setPressed(true);
            getParent().requestDisallowInterceptTouchEvent(true);
            if (listener != null) {
                listener.onStartTrackingTouch(this);
            }
        }
        if (action != MotionEvent.ACTION_CANCEL) {
            float room = getWidth() - mPaddingLeft - mPaddingRight;
            float share = room <= 0f ? 0f : Math.max(0f, Math.min(1f, (event.getX() - mPaddingLeft) / room));
            chosen(getMin() + Math.round(share * (getMax() - getMin())));
        }
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
            setPressed(false);
            if (listener != null) {
                listener.onStopTrackingTouch(this);
            }
        }
        return true;
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        int by = Math.max(1, (getMax() - getMin()) / 20);
        if (keyCode == KeyEvent.KEYCODE_DPAD_LEFT || keyCode == KeyEvent.KEYCODE_DPAD_RIGHT) {
            chosen(getProgress() + (keyCode == KeyEvent.KEYCODE_DPAD_LEFT ? -by : by));
            return true;
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float dp = getResources().getDisplayMetrics().density;
        float left = mPaddingLeft;
        float right = getWidth() - mPaddingRight;
        float middle = mPaddingTop + (getHeight() - mPaddingTop - mPaddingBottom) / 2f;
        float at = left + (right - left) * fraction();
        int color = isEnabled() ? progressColor() : 0xFF6E6E6E;
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColor(Color.multiplyAlpha(color, 77));
        canvas.drawRect(at, middle - dp, right, middle + dp, paint);
        paint.setColor(color);
        canvas.drawRect(left, middle - dp, at, middle + dp, paint);
        paint.setColor(thumbTint != null ? thumbTint.getDefaultColor() : color);
        canvas.drawCircle(at, middle, (isPressed() ? 9f : 6f) * dp, paint);
    }
}
