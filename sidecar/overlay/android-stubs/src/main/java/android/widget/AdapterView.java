package android.widget;

import android.content.Context;
import android.database.DataSetObserver;
import android.util.AttributeSet;
import android.view.View;
import android.view.ViewGroup;

/** Overlay of the pinned stub: a view that shows the rows of an {@link Adapter}. */
@android.annotation.Implemented
public abstract class AdapterView<T extends Adapter> extends ViewGroup {
    public static final int INVALID_POSITION = -1;

    public interface OnItemClickListener {
        void onItemClick(AdapterView<?> parent, View view, int position, long id);
    }

    public interface OnItemLongClickListener {
        boolean onItemLongClick(AdapterView<?> parent, View view, int position, long id);
    }

    public interface OnItemSelectedListener {
        void onItemSelected(AdapterView<?> parent, View view, int position, long id);

        void onNothingSelected(AdapterView<?> parent);
    }

    private OnItemClickListener clickListener;
    private OnItemLongClickListener longClickListener;
    private OnItemSelectedListener selectedListener;
    private T watched;
    private final DataSetObserver observer = new DataSetObserver() {
        @Override
        public void onChanged() {
            dataChanged();
        }

        @Override
        public void onInvalidated() {
            dataChanged();
        }
    };

    protected AdapterView(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public abstract T getAdapter();

    public abstract void setAdapter(T adapter);

    /** Another adapter: watch that one and no longer the old one. */
    protected final void watch(T adapter) {
        if (watched != null) {
            watched.unregisterDataSetObserver(observer);
        }
        watched = adapter;
        if (adapter != null) {
            adapter.registerDataSetObserver(observer);
        }
    }

    protected void dataChanged() { requestLayout(); }
    public void setOnItemClickListener(OnItemClickListener listener) { clickListener = listener; }
    public final OnItemClickListener getOnItemClickListener() { return clickListener; }
    public void setOnItemLongClickListener(OnItemLongClickListener listener) { longClickListener = listener; }
    public final OnItemLongClickListener getOnItemLongClickListener() { return longClickListener; }
    public void setOnItemSelectedListener(OnItemSelectedListener listener) { selectedListener = listener; }
    public final OnItemSelectedListener getOnItemSelectedListener() { return selectedListener; }

    public boolean performItemClick(View view, int position, long id) {
        if (clickListener == null) {
            return false;
        }
        clickListener.onItemClick(this, view, position, id);
        return true;
    }

    public int getCount() { return getAdapter() != null ? getAdapter().getCount() : 0; }
    public Object getItemAtPosition(int position) { return position < 0 || getAdapter() == null ? null : getAdapter().getItem(position); }
    public long getItemIdAtPosition(int position) { return position < 0 || getAdapter() == null ? -1L : getAdapter().getItemId(position); }
    public int getSelectedItemPosition() { return INVALID_POSITION; }
    public Object getSelectedItem() { return getItemAtPosition(getSelectedItemPosition()); }
    public long getSelectedItemId() { return getItemIdAtPosition(getSelectedItemPosition()); }
    public void setSelection(int position) {}
    public void setEmptyView(View emptyView) {}

    /** What is in here comes from the adapter. */
    @Override
    public void setOnClickListener(OnClickListener l) {
        throw new RuntimeException("Don't call setOnClickListener for an AdapterView. "
            + "You probably want setOnItemClickListener instead");
    }
}
