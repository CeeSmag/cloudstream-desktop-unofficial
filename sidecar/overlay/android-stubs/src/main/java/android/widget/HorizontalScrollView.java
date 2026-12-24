package android.widget;

import android.content.Context;
import android.util.AttributeSet;
import android.view.MotionEvent;
import android.view.View;

/** One child that may be wider than the view; {@link ScrollView}'s sibling. */
@android.annotation.Implemented
public class HorizontalScrollView extends FrameLayout {
    private float lastX = 0f;
    private boolean dragging = false;
    private boolean fillViewport = false;

    public HorizontalScrollView(Context context) {
        this(context, null);
    }

    public HorizontalScrollView(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public HorizontalScrollView(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    @Override
    protected void applyDefaultStyle(float density) {
        setHorizontalScrollBarEnabled(true);
        setFocusable(true);
        setDescendantFocusability(FOCUS_AFTER_DESCENDANTS);
    }

    public void setFillViewport(boolean fillViewport) {
        this.fillViewport = fillViewport;
        requestLayout();
    }

    @Override
    protected void measureChildWithMargins(View child, int parentWidthMeasureSpec, int widthUsed,
            int parentHeightMeasureSpec, int heightUsed) {
        MarginLayoutParams lp = (MarginLayoutParams) child.getLayoutParams();
        int down = mPaddingTop + mPaddingBottom + lp.topMargin + lp.bottomMargin + heightUsed;
        child.measure(MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED),
            getChildMeasureSpec(parentHeightMeasureSpec, down, lp.height));
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
        View child = getChildAt(0);
        int room = getMeasuredWidth() - mPaddingLeft - mPaddingRight;
        if (fillViewport && child != null && child.getMeasuredWidth() < room) {
            child.measure(MeasureSpec.makeMeasureSpec(room, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(child.getMeasuredHeight(), MeasureSpec.EXACTLY));
        }
    }

    private int scrollRange() {
        View child = getChildAt(0);
        return child == null ? 0 : Math.max(0, child.getWidth() - (getWidth() - mPaddingLeft - mPaddingRight));
    }

    @Override
    public void scrollTo(int x, int y) { super.scrollTo(Math.max(0, Math.min(x, scrollRange())), 0); }

    public final void smoothScrollTo(int x, int y) { scrollTo(x, y); }
    public final void smoothScrollBy(int dx, int dy) { scrollBy(dx, dy); }
    @Override protected int computeHorizontalScrollRange() { return getWidth() + scrollRange(); }

    public boolean fullScroll(int direction) {
        int before = getScrollX();
        scrollTo(direction == FOCUS_LEFT ? 0 : scrollRange(), 0);
        return before != getScrollX();
    }

    /** A wheel only turns up and down, so with Shift (or a wheel that tilts) it comes as sideways. */
    @Override
    public boolean onDesktopScroll(int dx, int dy) {
        int before = getScrollX();
        scrollBy(dx, 0);
        return dx != 0 && before != getScrollX();
    }

    @Override
    public boolean onInterceptTouchEvent(MotionEvent ev) {
        if (ev.getActionMasked() == MotionEvent.ACTION_DOWN) {
            lastX = ev.getX();
            dragging = false;
        } else if (ev.getActionMasked() == MotionEvent.ACTION_MOVE && scrollRange() > 0) {
            dragging = Math.abs(ev.getX() - lastX) > 8f * getResources().getDisplayMetrics().density;
        }
        return dragging;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_MOVE) {
            scrollBy(Math.round(lastX - event.getX()), 0);
        } else {
            dragging = false;
        }
        lastX = event.getX();
        return getChildCount() > 0;
    }

    @Override
    public void requestChildFocus(View child, View focused) {
        super.requestChildFocus(child, focused);
        int[] at = new int[2];
        int[] own = new int[2];
        focused.getLocationInWindow(at);
        getLocationInWindow(own);
        int left = at[0] - own[0];
        if (left < 0) {
            scrollBy(left, 0);
        } else if (left + focused.getWidth() > getWidth()) {
            scrollBy(Math.min(left, left + focused.getWidth() - getWidth()), 0);
        }
    }
}
