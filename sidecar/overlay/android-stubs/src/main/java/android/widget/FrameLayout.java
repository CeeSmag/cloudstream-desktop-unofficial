package android.widget;

import android.content.Context;
import android.content.res.DesktopAttributes;
import android.util.AttributeSet;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import java.util.ArrayList;
import java.util.List;

/** Overlay of the pinned {@code FrameLayout} stub: views on top of each other, by AOSP's rules (Apache License 2.0). */
@android.annotation.Implemented
public class FrameLayout extends ViewGroup {
    private boolean measureAll = false;

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public static final int UNSPECIFIED_GRAVITY = -1;
        public int gravity = UNSPECIFIED_GRAVITY;

        public LayoutParams() {
            super(WRAP_CONTENT, WRAP_CONTENT);
        }

        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(int width, int height, int gravity) {
            super(width, height);
            this.gravity = gravity;
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
            if (source instanceof LayoutParams) {
                gravity = ((LayoutParams) source).gravity;
            }
        }

        public LayoutParams(ViewGroup.MarginLayoutParams source) {
            this((ViewGroup.LayoutParams) source);
        }

        public LayoutParams(LayoutParams source) {
            this((ViewGroup.LayoutParams) source);
        }

        public LayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
            DesktopAttributes values = DesktopAttributes.Companion.of(attrs, c);
            Integer place = values != null ? values.number("layout_gravity") : null;
            gravity = place != null ? place : UNSPECIFIED_GRAVITY;
        }
    }

    public FrameLayout() {}

    public FrameLayout(Context context) {
        super(context);
    }

    public FrameLayout(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public FrameLayout(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }

    public FrameLayout(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        super(context, attrs);
    }

    public void setForegroundGravity(int foregroundGravity) {}
    public void setMeasureAllChildren(boolean measureAll) { this.measureAll = measureAll; }

    @Override
    protected ViewGroup.LayoutParams generateDefaultLayoutParams() {
        return new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT);
    }

    @Override public LayoutParams generateLayoutParams(AttributeSet attrs) { return new LayoutParams(getContext(), attrs); }
    @Override protected ViewGroup.LayoutParams generateLayoutParams(ViewGroup.LayoutParams p) { return new LayoutParams(p); }
    @Override protected boolean checkLayoutParams(ViewGroup.LayoutParams p) { return p instanceof LayoutParams; }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        boolean sizeOpen = MeasureSpec.getMode(widthMeasureSpec) != MeasureSpec.EXACTLY
            || MeasureSpec.getMode(heightMeasureSpec) != MeasureSpec.EXACTLY;
        List<View> filling = new ArrayList<>();
        int width = 0;
        int height = 0;
        int state = 0;
        for (View child : children) {
            if (!measureAll && child.getVisibility() == GONE) {
                continue;
            }
            measureChildWithMargins(child, widthMeasureSpec, 0, heightMeasureSpec, 0);
            LayoutParams lp = (LayoutParams) child.getLayoutParams();
            width = Math.max(width, child.getMeasuredWidth() + lp.leftMargin + lp.rightMargin);
            height = Math.max(height, child.getMeasuredHeight() + lp.topMargin + lp.bottomMargin);
            state = combineMeasuredStates(state, child.getMeasuredState());
            if (sizeOpen && (lp.width == LayoutParams.MATCH_PARENT || lp.height == LayoutParams.MATCH_PARENT)) {
                filling.add(child);
            }
        }
        width = Math.max(width + mPaddingLeft + mPaddingRight, getSuggestedMinimumWidth());
        height = Math.max(height + mPaddingTop + mPaddingBottom, getSuggestedMinimumHeight());
        setMeasuredDimension(resolveSizeAndState(width, widthMeasureSpec, state),
            resolveSizeAndState(height, heightMeasureSpec, state << 16));
        if (filling.size() > 1) {
            for (View child : filling) {
                measureFilling(child, widthMeasureSpec, heightMeasureSpec);
            }
        }
    }

    /** A child that fills this layout is as large as the largest of the others, once that is known. */
    private void measureFilling(View child, int widthMeasureSpec, int heightMeasureSpec) {
        LayoutParams lp = (LayoutParams) child.getLayoutParams();
        int across = mPaddingLeft + mPaddingRight + lp.leftMargin + lp.rightMargin;
        int down = mPaddingTop + mPaddingBottom + lp.topMargin + lp.bottomMargin;
        child.measure(
            lp.width == LayoutParams.MATCH_PARENT
                ? MeasureSpec.makeMeasureSpec(Math.max(0, getMeasuredWidth() - across), MeasureSpec.EXACTLY)
                : getChildMeasureSpec(widthMeasureSpec, across, lp.width),
            lp.height == LayoutParams.MATCH_PARENT
                ? MeasureSpec.makeMeasureSpec(Math.max(0, getMeasuredHeight() - down), MeasureSpec.EXACTLY)
                : getChildMeasureSpec(heightMeasureSpec, down, lp.height));
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        for (View child : children) {
            if (child.getVisibility() != GONE) {
                place(child, r - l, b - t);
            }
        }
    }

    private void place(View child, int parentWidth, int parentHeight) {
        LayoutParams lp = (LayoutParams) child.getLayoutParams();
        int w = child.getMeasuredWidth();
        int h = child.getMeasuredHeight();
        int gravity = lp.gravity == LayoutParams.UNSPECIFIED_GRAVITY ? Gravity.TOP | Gravity.START : lp.gravity;
        int x;
        switch (gravity & Gravity.HORIZONTAL_GRAVITY_MASK) {
            case Gravity.CENTER_HORIZONTAL:
                x = mPaddingLeft + (parentWidth - mPaddingLeft - mPaddingRight - w) / 2 + lp.leftMargin - lp.rightMargin;
                break;
            case Gravity.RIGHT:
                x = parentWidth - mPaddingRight - w - lp.rightMargin;
                break;
            default:
                x = mPaddingLeft + lp.leftMargin;
        }
        int y;
        switch (gravity & Gravity.VERTICAL_GRAVITY_MASK) {
            case Gravity.CENTER_VERTICAL:
                y = mPaddingTop + (parentHeight - mPaddingTop - mPaddingBottom - h) / 2 + lp.topMargin - lp.bottomMargin;
                break;
            case Gravity.BOTTOM:
                y = parentHeight - mPaddingBottom - h - lp.bottomMargin;
                break;
            default:
                y = mPaddingTop + lp.topMargin;
        }
        child.layout(x, y, x + w, y + h);
    }
}
