package androidx.recyclerview.widget;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Rect;
import android.util.AttributeSet;
import android.view.DesktopRows;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * A list, row or grid of many items of which only those in sight exist. Lines and grids of the
 * standard layout managers are laid out; a plugin's own layout manager is shown as a list.
 */
@android.annotation.Implemented
public class RecyclerView extends ViewGroup {
    public static final int NO_POSITION = -1;
    public static final long NO_ID = -1L;
    public static final int INVALID_TYPE = -1;
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;
    public static final int SCROLL_STATE_IDLE = 0;
    public static final int SCROLL_STATE_DRAGGING = 1;
    public static final int SCROLL_STATE_SETTLING = 2;

    /** Told when the items changed. */
    public abstract static class AdapterDataObserver {
        public void onChanged() {}
        public void onItemRangeChanged(int positionStart, int itemCount) {}
        public void onItemRangeInserted(int positionStart, int itemCount) {}
        public void onItemRangeRemoved(int positionStart, int itemCount) {}
        public void onItemRangeMoved(int fromPosition, int toPosition, int itemCount) {}
    }

    public abstract static class Adapter<VH extends ViewHolder> {
        private final List<AdapterDataObserver> observers = new CopyOnWriteArrayList<>();
        private boolean stableIds = false;

        public abstract VH onCreateViewHolder(ViewGroup parent, int viewType);

        public abstract void onBindViewHolder(VH holder, int position);

        public abstract int getItemCount();

        public void onBindViewHolder(VH holder, int position, List<Object> payloads) { onBindViewHolder(holder, position); }

        public final VH createViewHolder(ViewGroup parent, int viewType) {
            VH holder = onCreateViewHolder(parent, viewType);
            holder.type = viewType;
            return holder;
        }

        public final void bindViewHolder(VH holder, int position) {
            holder.position = position;
            onBindViewHolder(holder, position, java.util.Collections.emptyList());
        }

        public int getItemViewType(int position) { return 0; }
        public long getItemId(int position) { return NO_ID; }
        public void setHasStableIds(boolean hasStableIds) { stableIds = hasStableIds; }
        public final boolean hasStableIds() { return stableIds; }
        public void onViewRecycled(VH holder) {}
        public boolean onFailedToRecycleView(VH holder) { return false; }
        public void onViewAttachedToWindow(VH holder) {}
        public void onViewDetachedFromWindow(VH holder) {}
        public void onAttachedToRecyclerView(RecyclerView recyclerView) {}
        public void onDetachedFromRecyclerView(RecyclerView recyclerView) {}
        public void registerAdapterDataObserver(AdapterDataObserver observer) { observers.add(observer); }
        public void unregisterAdapterDataObserver(AdapterDataObserver observer) { observers.remove(observer); }
        public final boolean hasObservers() { return !observers.isEmpty(); }
        public final void notifyDataSetChanged() { observers.forEach(AdapterDataObserver::onChanged); }
        public final void notifyItemChanged(int position) { notifyItemRangeChanged(position, 1); }
        public final void notifyItemChanged(int position, Object payload) { notifyItemRangeChanged(position, 1); }

        public final void notifyItemRangeChanged(int positionStart, int itemCount) {
            observers.forEach(observer -> observer.onItemRangeChanged(positionStart, itemCount));
        }

        public final void notifyItemRangeChanged(int positionStart, int itemCount, Object payload) {
            notifyItemRangeChanged(positionStart, itemCount);
        }

        public final void notifyItemInserted(int position) { notifyItemRangeInserted(position, 1); }

        public final void notifyItemRangeInserted(int positionStart, int itemCount) {
            observers.forEach(observer -> observer.onItemRangeInserted(positionStart, itemCount));
        }

        public final void notifyItemRemoved(int position) { notifyItemRangeRemoved(position, 1); }

        public final void notifyItemRangeRemoved(int positionStart, int itemCount) {
            observers.forEach(observer -> observer.onItemRangeRemoved(positionStart, itemCount));
        }

        public final void notifyItemMoved(int fromPosition, int toPosition) {
            observers.forEach(observer -> observer.onItemRangeMoved(fromPosition, toPosition, 1));
        }
    }

    public abstract static class ViewHolder {
        public final View itemView;
        int position = NO_POSITION;
        int type = INVALID_TYPE;
        Adapter<?> owner;

        public ViewHolder(View itemView) {
            if (itemView == null) {
                throw new IllegalArgumentException("itemView may not be null");
            }
            this.itemView = itemView;
        }

        public final int getAdapterPosition() { return position; }
        public final int getBindingAdapterPosition() { return position; }
        public final int getAbsoluteAdapterPosition() { return position; }
        public final int getLayoutPosition() { return position; }
        public final int getItemViewType() { return type; }
        public final long getItemId() { return owner != null && position >= 0 ? owner.getItemId(position) : NO_ID; }
        public final Adapter<? extends ViewHolder> getBindingAdapter() { return owner; }
        public final void setIsRecyclable(boolean recyclable) {}
    }

    /** Which way the items run; see {@link LinearLayoutManager} and {@link GridLayoutManager}. */
    public abstract static class LayoutManager {
        RecyclerView list;

        public LayoutParams generateDefaultLayoutParams() {
            return new LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        }

        public void onLayoutChildren(Recycler recycler, State state) {}
        public boolean canScrollHorizontally() { return false; }
        public boolean canScrollVertically() { return true; }
        public void scrollToPosition(int position) {
            if (list != null) {
                list.scrollToPosition(position);
            }
        }

        public int getItemCount() { return list != null && list.adapter != null ? list.adapter.getItemCount() : 0; }
        public int getChildCount() { return list != null ? list.getChildCount() : 0; }
        public View getChildAt(int index) { return list != null ? list.getChildAt(index) : null; }
        public View findViewByPosition(int position) { return list != null ? list.rows.viewAt(position) : null; }
        public int getPosition(View view) { return list != null ? list.getChildAdapterPosition(view) : NO_POSITION; }
        public void requestLayout() {
            if (list != null) {
                list.requestLayout();
            }
        }

        public void setItemPrefetchEnabled(boolean enabled) {}
        public void setAutoMeasureEnabled(boolean enabled) {}
        int columns() { return 1; }
    }

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
        }

        public LayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
        }
    }

    public abstract static class ItemDecoration {
        public void onDraw(Canvas c, RecyclerView parent, State state) {}
        public void onDrawOver(Canvas c, RecyclerView parent, State state) {}
        public void getItemOffsets(Rect outRect, View view, RecyclerView parent, State state) { outRect.set(0, 0, 0, 0); }
    }

    public abstract static class OnScrollListener {
        public void onScrollStateChanged(RecyclerView recyclerView, int newState) {}
        public void onScrolled(RecyclerView recyclerView, int dx, int dy) {}
    }

    public abstract static class ItemAnimator {
        public void setChangeDuration(long changeDuration) {}
        public void setAddDuration(long addDuration) {}
        public void setRemoveDuration(long removeDuration) {}
        public void setMoveDuration(long moveDuration) {}
    }

    public static class State {
        private int items;

        public int getItemCount() { return items; }
        public boolean isPreLayout() { return false; }
    }

    public static final class Recycler {}

    public static class RecycledViewPool {
        public void setMaxRecycledViews(int viewType, int max) {}
        public void clear() {}
    }

    private Adapter<ViewHolder> adapter;
    private LayoutManager layoutManager;
    private DesktopRows rows = rows(false);
    private final Map<View, ViewHolder> holders = new HashMap<>();
    private final List<ItemDecoration> decorations = new CopyOnWriteArrayList<>();
    private final List<OnScrollListener> scrollListeners = new CopyOnWriteArrayList<>();
    private final State state = new State();
    private ItemAnimator itemAnimator;
    private float lastX = 0f;
    private float lastY = 0f;
    private boolean dragging = false;

    private final AdapterDataObserver observer = new AdapterDataObserver() {
        @Override
        public void onChanged() { rows.changed(); }

        @Override
        public void onItemRangeChanged(int positionStart, int itemCount) { rows.changed(); }

        @Override
        public void onItemRangeInserted(int positionStart, int itemCount) { rows.changed(); }

        @Override
        public void onItemRangeRemoved(int positionStart, int itemCount) { rows.changed(); }

        @Override
        public void onItemRangeMoved(int fromPosition, int toPosition, int itemCount) { rows.changed(); }
    };

    public RecyclerView() {
        this(null);
    }

    public RecyclerView(Context context) {
        this(context, null);
    }

    public RecyclerView(Context context, AttributeSet attrs) {
        super(context, attrs);
        setFocusableInTouchMode(true);
        setDescendantFocusability(FOCUS_AFTER_DESCENDANTS);
    }

    public RecyclerView(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    private DesktopRows rows(boolean sideways) {
        return new DesktopRows(this, new DesktopRows.Source() {
            @Override
            public int count() { return adapter != null ? adapter.getItemCount() : 0; }

            @Override
            public int typeOf(int position) { return adapter.getItemViewType(position); }

            @Override
            public View viewFor(int position, View reuse) { return bound(position, reuse); }

            @Override
            public void released(View view) {
                ViewHolder holder = holders.get(view);
                if (holder != null && adapter != null) {
                    adapter.onViewDetachedFromWindow(holder);
                    adapter.onViewRecycled(holder);
                    holder.position = NO_POSITION;
                }
            }

            @Override
            public void insets(View view, int position, Rect into) { offsets(view, into); }
        }, sideways);
    }

    private View bound(int position, View reuse) {
        ViewHolder holder = reuse != null ? holders.get(reuse) : null;
        if (holder == null) {
            holder = adapter.createViewHolder(this, adapter.getItemViewType(position));
            holder.owner = adapter;
            holders.put(holder.itemView, holder);
            ViewGroup.LayoutParams lp = holder.itemView.getLayoutParams();
            if (!(lp instanceof LayoutParams)) {
                holder.itemView.setLayoutParams(lp != null ? new LayoutParams(lp) : rowParams());
            }
        }
        adapter.bindViewHolder(holder, position);
        adapter.onViewAttachedToWindow(holder);
        return holder.itemView;
    }

    private LayoutParams rowParams() {
        return layoutManager != null ? layoutManager.generateDefaultLayoutParams()
            : new LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
    }

    private void offsets(View view, Rect into) {
        into.setEmpty();
        Rect one = new Rect();
        for (ItemDecoration decoration : decorations) {
            one.setEmpty();
            decoration.getItemOffsets(one, view, this, state);
            into.set(into.left + one.left, into.top + one.top, into.right + one.right, into.bottom + one.bottom);
        }
    }

    private boolean sideways() {
        return layoutManager instanceof LinearLayoutManager
            && ((LinearLayoutManager) layoutManager).getOrientation() == HORIZONTAL;
    }

    void rebuildRows() {
        rows.reset();
        rows = rows(sideways());
        rows.setColumns(layoutManager != null ? layoutManager.columns() : 1);
    }

    @SuppressWarnings("unchecked")
    public void setAdapter(Adapter adapter) {
        if (this.adapter != null) {
            this.adapter.unregisterAdapterDataObserver(observer);
            this.adapter.onDetachedFromRecyclerView(this);
        }
        rows.reset();
        holders.clear();
        this.adapter = adapter;
        if (adapter != null) {
            adapter.registerAdapterDataObserver(observer);
            adapter.onAttachedToRecyclerView(this);
        }
    }

    public Adapter getAdapter() { return adapter; }
    public void swapAdapter(Adapter adapter, boolean removeAndRecycleExistingViews) { setAdapter(adapter); }

    public void setLayoutManager(LayoutManager layout) {
        if (layoutManager != null) {
            layoutManager.list = null;
        }
        layoutManager = layout;
        if (layout != null) {
            layout.list = this;
        }
        rebuildRows();
    }

    public LayoutManager getLayoutManager() { return layoutManager; }
    public void setHasFixedSize(boolean hasFixedSize) {}
    public void setItemViewCacheSize(int size) {}
    public void setRecycledViewPool(RecycledViewPool pool) {}
    public RecycledViewPool getRecycledViewPool() { return new RecycledViewPool(); }
    public void setItemAnimator(ItemAnimator animator) { itemAnimator = animator; }
    public ItemAnimator getItemAnimator() { return itemAnimator; }

    public void addItemDecoration(ItemDecoration decor) {
        decorations.add(decor);
        requestLayout();
    }

    public void addItemDecoration(ItemDecoration decor, int index) {
        decorations.add(index < 0 ? decorations.size() : index, decor);
        requestLayout();
    }

    public void removeItemDecoration(ItemDecoration decor) {
        decorations.remove(decor);
        requestLayout();
    }

    public int getItemDecorationCount() { return decorations.size(); }
    public ItemDecoration getItemDecorationAt(int index) { return decorations.get(index); }
    public void invalidateItemDecorations() { requestLayout(); }
    public void addOnScrollListener(OnScrollListener listener) { scrollListeners.add(listener); }
    public void removeOnScrollListener(OnScrollListener listener) { scrollListeners.remove(listener); }
    public void clearOnScrollListeners() { scrollListeners.clear(); }
    public void scrollToPosition(int position) { rows.scrollTo(position, 0); }
    public void smoothScrollToPosition(int position) { scrollToPosition(position); }
    @Override public void scrollBy(int x, int y) { move(x, y); }
    public void smoothScrollBy(int dx, int dy) { move(dx, dy); }
    public void stopScroll() {}
    public int getScrollState() { return dragging ? SCROLL_STATE_DRAGGING : SCROLL_STATE_IDLE; }
    int firstPosition() { return rows.firstPosition(); }
    int lastPosition() { return rows.lastPosition(); }
    public int getChildAdapterPosition(View child) { return rows.positionOf(child); }
    public int getChildLayoutPosition(View child) { return rows.positionOf(child); }
    public ViewHolder getChildViewHolder(View child) { return holders.get(child); }
    public ViewHolder findViewHolderForAdapterPosition(int position) { return holders.get(rows.viewAt(position)); }
    public ViewHolder findViewHolderForLayoutPosition(int position) { return findViewHolderForAdapterPosition(position); }

    private boolean move(int dx, int dy) {
        boolean across = sideways();
        boolean moved = rows.scrollBy(across ? dx : dy);
        if (moved) {
            scrollListeners.forEach(listener -> listener.onScrolled(this, across ? dx : 0, across ? 0 : dy));
        }
        return moved;
    }

    @Override public boolean onDesktopScroll(int dx, int dy) { return move(dx != 0 ? dx : dy, dy); }
    @Override public boolean canScrollVertically(int direction) { return !sideways() && rows.canScroll(direction); }
    @Override public boolean canScrollHorizontally(int direction) { return sideways() && rows.canScroll(direction); }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        state.items = adapter != null ? adapter.getItemCount() : 0;
        boolean across = sideways();
        int width = MeasureSpec.getSize(widthMeasureSpec);
        int height = MeasureSpec.getSize(heightMeasureSpec);
        int alongSpec = across ? widthMeasureSpec : heightMeasureSpec;
        if (MeasureSpec.getMode(alongSpec) != MeasureSpec.EXACTLY) {
            int limit = MeasureSpec.getMode(alongSpec) == MeasureSpec.AT_MOST ? MeasureSpec.getSize(alongSpec) : Integer.MAX_VALUE / 2;
            int along = rows.measureAlong(width, height, limit);
            width = across ? along : width;
            height = across ? height : along;
        }
        if (across && MeasureSpec.getMode(heightMeasureSpec) != MeasureSpec.EXACTLY) {
            rows.measureAlong(width, height, width);
            int tallest = 0;
            for (View child : children) {
                tallest = Math.max(tallest, child.getMeasuredHeight());
            }
            height = resolveSize(tallest + getPaddingTop() + getPaddingBottom(), heightMeasureSpec);
        }
        setMeasuredDimension(width, height);
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        if (layoutManager != null && !(layoutManager instanceof LinearLayoutManager)) {
            layoutManager.onLayoutChildren(new Recycler(), state);
        }
        rows.layout(r - l, b - t);
    }

    @Override
    protected void dispatchDraw(Canvas canvas) {
        decorations.forEach(decoration -> decoration.onDraw(canvas, this, state));
        super.dispatchDraw(canvas);
        decorations.forEach(decoration -> decoration.onDrawOver(canvas, this, state));
    }

    @Override protected ViewGroup.LayoutParams generateDefaultLayoutParams() { return rowParams(); }
    @Override public ViewGroup.LayoutParams generateLayoutParams(AttributeSet attrs) { return new LayoutParams(getContext(), attrs); }
    @Override protected ViewGroup.LayoutParams generateLayoutParams(ViewGroup.LayoutParams p) { return new LayoutParams(p); }
    @Override protected boolean checkLayoutParams(ViewGroup.LayoutParams p) { return p instanceof LayoutParams; }

    @Override
    public boolean onInterceptTouchEvent(MotionEvent ev) {
        if (ev.getActionMasked() == MotionEvent.ACTION_DOWN) {
            dragging = false;
            lastX = ev.getX();
            lastY = ev.getY();
        } else if (ev.getActionMasked() == MotionEvent.ACTION_MOVE) {
            float by = sideways() ? ev.getX() - lastX : ev.getY() - lastY;
            if (Math.abs(by) > 8f * getResources().getDisplayMetrics().density) {
                dragging = true;
                lastX = ev.getX();
                lastY = ev.getY();
            }
        } else {
            dragging = false;
        }
        return dragging;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_MOVE && (dragging || onInterceptTouchEvent(event))) {
            move(Math.round(lastX - event.getX()), Math.round(lastY - event.getY()));
            lastX = event.getX();
            lastY = event.getY();
        }
        return true;
    }
}
