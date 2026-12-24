package androidx.recyclerview.widget;

import android.content.Context;

/** Items in columns of the same width. */
@android.annotation.Implemented
public class GridLayoutManager extends LinearLayoutManager {
    /** How many columns an item takes; every item takes one here. */
    public abstract static class SpanSizeLookup {
        public abstract int getSpanSize(int position);
    }

    private int spanCount;
    private SpanSizeLookup lookup;

    public GridLayoutManager(Context context, int spanCount) {
        this(context, spanCount, VERTICAL, false);
    }

    public GridLayoutManager(Context context, int spanCount, int orientation, boolean reverseLayout) {
        super(context, orientation, reverseLayout);
        this.spanCount = spanCount;
    }

    public int getSpanCount() { return spanCount; }

    public void setSpanCount(int spanCount) {
        this.spanCount = spanCount;
        if (list != null) {
            list.rebuildRows();
        }
    }

    public void setSpanSizeLookup(SpanSizeLookup spanSizeLookup) { lookup = spanSizeLookup; }
    public SpanSizeLookup getSpanSizeLookup() { return lookup; }
    @Override int columns() { return spanCount; }
}
