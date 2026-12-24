package androidx.recyclerview.widget;

import android.content.Context;
import android.util.AttributeSet;

/** Items one after the other, downwards or sideways. */
@android.annotation.Implemented
public class LinearLayoutManager extends RecyclerView.LayoutManager {
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;

    private int orientation;

    public LinearLayoutManager() {
        this(null);
    }

    public LinearLayoutManager(Context context) {
        this(context, VERTICAL, false);
    }

    public LinearLayoutManager(Context context, int orientation, boolean reverseLayout) {
        this.orientation = orientation;
    }

    public LinearLayoutManager(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this(context);
    }

    public int getOrientation() { return orientation; }

    public void setOrientation(int orientation) {
        this.orientation = orientation;
        if (list != null) {
            list.rebuildRows();
        }
    }

    public void setReverseLayout(boolean reverseLayout) {}
    public void setStackFromEnd(boolean stackFromEnd) {}
    @Override public boolean canScrollHorizontally() { return orientation == HORIZONTAL; }
    @Override public boolean canScrollVertically() { return orientation == VERTICAL; }
    public void scrollToPositionWithOffset(int position, int offset) { scrollToPosition(position); }
    public int findFirstVisibleItemPosition() { return list != null ? list.firstPosition() : RecyclerView.NO_POSITION; }
    public int findFirstCompletelyVisibleItemPosition() { return findFirstVisibleItemPosition(); }
    public int findLastVisibleItemPosition() { return list != null ? list.lastPosition() : RecyclerView.NO_POSITION; }
    public int findLastCompletelyVisibleItemPosition() { return findLastVisibleItemPosition(); }
}
