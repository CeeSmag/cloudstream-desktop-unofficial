package android.widget;

import android.content.Context;
import android.content.res.DesktopAttributes;
import android.util.AttributeSet;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;

/**
 * Overlay of the pinned {@code ScrollView} stub: one child that may be taller than the view, moved by
 * dragging, the mouse wheel, the keys and by focus going to something out of sight.
 */
@android.annotation.Implemented
public class ScrollView extends FrameLayout {
    /** How far a finger moves before it scrolls instead of pressing. */
    private static final float TOUCH_SLOP_DP = 8f;

    private boolean fillViewport = false;
    private float lastY = 0f;
    private boolean dragging = false;

    public ScrollView() {}

    public ScrollView(Context context) {
        this(context, null);
    }

    public ScrollView(Context context, AttributeSet attrs) {
        super(context, attrs);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        Boolean fill = values != null ? values.flag("fillViewport") : null;
        fillViewport = fill != null && fill;
    }

    public ScrollView(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public ScrollView(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this(context, attrs);
    }

    @Override
    protected void applyDefaultStyle(float density) {
        setVerticalScrollBarEnabled(true);
        setFocusable(true);
        setDescendantFocusability(FOCUS_AFTER_DESCENDANTS);
    }

    @Override
    public void addView(View child, int index, ViewGroup.LayoutParams params) {
        if (getChildCount() > 0) {
            throw new IllegalStateException("ScrollView can host only one direct child");
        }
        super.addView(child, index, params);
    }

    public boolean isFillViewport() { return fillViewport; }

    public void setFillViewport(boolean fillViewport) {
        this.fillViewport = fillViewport;
        requestLayout();
    }

    public void setSmoothScrollingEnabled(boolean smoothScrollingEnabled) {}

    @Override
    protected void measureChildWithMargins(View child, int parentWidthMeasureSpec, int widthUsed,
            int parentHeightMeasureSpec, int heightUsed) {
        MarginLayoutParams lp = (MarginLayoutParams) child.getLayoutParams();
        int across = mPaddingLeft + mPaddingRight + lp.leftMargin + lp.rightMargin + widthUsed;
        child.measure(getChildMeasureSpec(parentWidthMeasureSpec, across, lp.width),
            MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED));
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
        View child = getChildAt(0);
        if (!fillViewport || child == null || MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.UNSPECIFIED) {
            return;
        }
        MarginLayoutParams lp = (MarginLayoutParams) child.getLayoutParams();
        int room = getMeasuredHeight() - mPaddingTop - mPaddingBottom - lp.topMargin - lp.bottomMargin;
        if (child.getMeasuredHeight() < room) {
            child.measure(getChildMeasureSpec(widthMeasureSpec,
                mPaddingLeft + mPaddingRight + lp.leftMargin + lp.rightMargin, lp.width),
                MeasureSpec.makeMeasureSpec(room, MeasureSpec.EXACTLY));
        }
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        super.onLayout(changed, l, t, r, b);
        scrollTo(getScrollX(), getScrollY());
    }

    protected final int scrollRange() {
        View child = getChildAt(0);
        if (child == null) {
            return 0;
        }
        MarginLayoutParams lp = (MarginLayoutParams) child.getLayoutParams();
        int content = child.getHeight() + lp.topMargin + lp.bottomMargin;
        return Math.max(0, content - (getHeight() - mPaddingTop - mPaddingBottom));
    }

    /** Never beyond the content, whoever asks. */
    @Override
    public void scrollTo(int x, int y) { super.scrollTo(0, Math.max(0, Math.min(y, scrollRange()))); }

    public final void smoothScrollTo(int x, int y) { scrollTo(x, y); }
    public final void smoothScrollBy(int dx, int dy) { scrollBy(dx, dy); }
    public void fling(int velocityY) {}

    @Override
    protected int computeVerticalScrollRange() { return getHeight() + scrollRange(); }

    public boolean fullScroll(int direction) {
        int before = getScrollY();
        scrollTo(0, direction == FOCUS_UP ? 0 : scrollRange());
        return before != getScrollY();
    }

    public boolean pageScroll(int direction) { return arrow(direction == FOCUS_UP ? -getHeight() : getHeight()); }
    public boolean arrowScroll(int direction) { return arrow(direction == FOCUS_UP ? -getHeight() / 2 : getHeight() / 2); }

    private boolean arrow(int by) {
        int before = getScrollY();
        scrollBy(0, by);
        return before != getScrollY();
    }

    @Override
    public boolean onDesktopScroll(int dx, int dy) { return arrow(dy); }

    @Override
    public boolean onInterceptTouchEvent(MotionEvent ev) {
        if (ev.getActionMasked() == MotionEvent.ACTION_DOWN) {
            lastY = ev.getY();
            dragging = false;
        } else if (ev.getActionMasked() == MotionEvent.ACTION_MOVE && scrollRange() > 0) {
            float slop = TOUCH_SLOP_DP * getResources().getDisplayMetrics().density;
            dragging = Math.abs(ev.getY() - lastY) > slop;
            // Scrolling starts here, not where the finger went down.
            lastY = dragging ? ev.getY() : lastY;
        }
        return dragging;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                lastY = event.getY();
                return getChildCount() > 0;
            case MotionEvent.ACTION_MOVE:
                scrollBy(0, Math.round(lastY - event.getY()));
                lastY = event.getY();
                return true;
            default:
                dragging = false;
                return true;
        }
    }

    @Override
    public void requestChildFocus(View child, View focused) {
        super.requestChildFocus(child, focused);
        // Once laid out: a view focused right after it was added has no place yet.
        if (focused.getWidth() == 0 && focused.getHeight() == 0) {
            post(() -> reveal(focused));
        } else {
            reveal(focused);
        }
    }

    private void reveal(View focused) {
        if (!focused.isFocused()) {
            return;
        }
        int[] at = new int[2];
        int[] own = new int[2];
        focused.getLocationInWindow(at);
        getLocationInWindow(own);
        int top = at[1] - own[1];
        int bottom = top + focused.getHeight();
        if (top < 0) {
            scrollBy(0, top);
        } else if (bottom > getHeight()) {
            scrollBy(0, Math.min(top, bottom - getHeight()));
        }
    }
}
