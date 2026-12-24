package androidx.core.widget;

import android.content.Context;
import android.util.AttributeSet;
import android.view.View;

/** AndroidX's scroll view, which on Android extends {@code FrameLayout}; it scrolls the same way. */
@android.annotation.Implemented
public class NestedScrollView extends android.widget.ScrollView {
    /** Told of every scroll, as {@code View.OnScrollChangeListener} but with this view's type. */
    public interface OnScrollChangeListener {
        void onScrollChange(NestedScrollView v, int scrollX, int scrollY, int oldScrollX, int oldScrollY);
    }

    public NestedScrollView(Context context) {
        super(context);
    }

    public NestedScrollView(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public NestedScrollView(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }

    public void setOnScrollChangeListener(OnScrollChangeListener listener) {
        super.setOnScrollChangeListener(listener == null ? null
            : (View.OnScrollChangeListener) (v, x, y, oldX, oldY) -> listener.onScrollChange(this, x, y, oldX, oldY));
    }
}
