package android.widget;

import android.content.Context;
import android.util.AttributeSet;
import android.view.View;
import android.view.ViewGroup;

/**
 * Standard Android {@code AbsoluteLayout} base class for {@link android.webkit.WebView}.
 * Gives {@code WebView} the real {@code ViewGroup} inheritance chain ({@code removeAllViews}, etc.).
 */
@android.annotation.Implemented
public class AbsoluteLayout extends ViewGroup {
    public AbsoluteLayout(Context context) {
        super(context);
    }

    public AbsoluteLayout(Context context, Object attrs) {
        super(context, attrs);
    }

    public AbsoluteLayout(Context context, Object attrs, int defStyleAttr) {
        super(context, attrs);
    }

    public static class LayoutParams extends ViewGroup.LayoutParams {
        public int x;
        public int y;

        public LayoutParams(int width, int height, int x, int y) {
            super(width, height);
            this.x = x;
            this.y = y;
        }

        public LayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
        }
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        measureChildren(widthMeasureSpec, heightMeasureSpec);
        int width = getSuggestedMinimumWidth();
        int height = getSuggestedMinimumHeight();
        for (View child : children) {
            width = Math.max(width, xOf(child) + child.getMeasuredWidth() + mPaddingLeft + mPaddingRight);
            height = Math.max(height, yOf(child) + child.getMeasuredHeight() + mPaddingTop + mPaddingBottom);
        }
        setMeasuredDimension(resolveSize(width, widthMeasureSpec), resolveSize(height, heightMeasureSpec));
    }

    private static int xOf(View child) {
        return child.getLayoutParams() instanceof LayoutParams ? ((LayoutParams) child.getLayoutParams()).x : 0;
    }

    private static int yOf(View child) {
        return child.getLayoutParams() instanceof LayoutParams ? ((LayoutParams) child.getLayoutParams()).y : 0;
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        for (View child : children) {
            int x = mPaddingLeft + xOf(child);
            int y = mPaddingTop + yOf(child);
            child.layout(x, y, x + child.getMeasuredWidth(), y + child.getMeasuredHeight());
        }
    }
}
