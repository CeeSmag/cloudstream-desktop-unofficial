package android.widget;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.content.res.DesktopTheme;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Rect;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.RippleDrawable;
import android.util.AttributeSet;
import android.view.DesktopRows;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import java.util.TreeSet;

/** Overlay of the pinned {@code ListView} stub: the rows of an adapter, clicked, chosen and scrolled. */
@android.annotation.Implemented
public class ListView extends AdapterView<ListAdapter> {
    public static final int CHOICE_MODE_NONE = 0;
    public static final int CHOICE_MODE_SINGLE = 1;
    public static final int CHOICE_MODE_MULTIPLE = 2;

    private ListAdapter adapter;
    private int choiceMode = CHOICE_MODE_NONE;
    private final TreeSet<Integer> chosen = new TreeSet<>();
    private Drawable divider;
    private int dividerHeight = 0;
    private float lastY = 0f;
    private boolean dragging = false;

    private final DesktopRows rows = new DesktopRows(this, new DesktopRows.Source() {
        @Override
        public int count() { return adapter != null ? adapter.getCount() : 0; }

        @Override
        public int typeOf(int position) { return adapter.getItemViewType(position); }

        @Override
        public View viewFor(int position, View reuse) { return row(position, reuse); }

        @Override
        public void released(View view) {}

        @Override
        public void insets(View view, int position, Rect into) {}
    }, false);

    public ListView() {
        this(null);
    }

    public ListView(Context context) {
        this(context, null);
    }

    public ListView(Context context, AttributeSet attrs) {
        super(context, attrs);
        setVerticalScrollBarEnabled(true);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            divider = values.drawable("divider");
            Integer height = values.size("dividerHeight");
            setDividerHeight(height != null ? height : 0);
            Integer mode = values.number("choiceMode");
            choiceMode = mode != null ? mode : CHOICE_MODE_NONE;
        }
    }

    public ListView(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    private View row(int position, View reuse) {
        View view = adapter.getView(position, reuse, this);
        if (view.getLayoutParams() == null) {
            view.setLayoutParams(new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        }
        if (view instanceof Checkable) {
            ((Checkable) view).setChecked(chosen.contains(position));
        } else {
            view.setActivated(chosen.contains(position));
        }
        return view;
    }

    @Override public ListAdapter getAdapter() { return adapter; }

    @Override
    public void setAdapter(ListAdapter adapter) {
        this.adapter = adapter;
        watch(adapter);
        rows.reset();
    }

    @Override protected void dataChanged() { rows.changed(); }

    // ---- chosen rows ----

    public int getChoiceMode() { return choiceMode; }

    public void setChoiceMode(int choiceMode) {
        this.choiceMode = choiceMode;
        clearChoices();
    }

    public void clearChoices() {
        chosen.clear();
        rows.changed();
    }

    public boolean isItemChecked(int position) { return chosen.contains(position); }
    public int getCheckedItemPosition() { return chosen.isEmpty() ? INVALID_POSITION : chosen.first(); }
    public int getCheckedItemCount() { return chosen.size(); }

    public android.util.SparseBooleanArray getCheckedItemPositions() {
        android.util.SparseBooleanArray positions = new android.util.SparseBooleanArray();
        for (int position : chosen) {
            positions.put(position, true);
        }
        return positions;
    }

    public void setItemChecked(int position, boolean value) {
        if (choiceMode == CHOICE_MODE_NONE) {
            return;
        }
        if (choiceMode == CHOICE_MODE_SINGLE) {
            chosen.clear();
        }
        if (value) {
            chosen.add(position);
        } else {
            chosen.remove(position);
        }
        rows.changed();
    }

    @Override
    public boolean performItemClick(View view, int position, long id) {
        if (choiceMode == CHOICE_MODE_SINGLE) {
            setItemChecked(position, true);
        } else if (choiceMode == CHOICE_MODE_MULTIPLE) {
            setItemChecked(position, !isItemChecked(position));
        }
        return super.performItemClick(view, position, id) || choiceMode != CHOICE_MODE_NONE;
    }

    /** Kept from the pinned stub. */
    public boolean performItemClick(int position) {
        return performItemClick(rows.viewAt(position), position, getItemIdAtPosition(position));
    }

    // ---- look ----

    public void setDivider(Drawable divider) {
        this.divider = divider;
        setDividerHeight(divider != null ? Math.max(0, divider.getIntrinsicHeight()) : 0);
    }

    public Drawable getDivider() { return divider; }

    public final void setDividerHeight(int height) {
        dividerHeight = height;
        rows.setGap(height);
    }

    public int getDividerHeight() { return dividerHeight; }
    public void setSelector(Drawable sel) {}
    public void setSelector(int resId) {}
    public void setCacheColorHint(int color) {}
    public void setFastScrollEnabled(boolean enabled) {}
    public void setStackFromBottom(boolean stackFromBottom) {}
    public void setTranscriptMode(int mode) {}
    public void addHeaderView(View v) {}
    public void addFooterView(View v) {}
    @Override public void setSelection(int position) { rows.scrollTo(position, 0); }
    public void smoothScrollToPosition(int position) { rows.scrollTo(position, 0); }
    public int getFirstVisiblePosition() { return rows.firstPosition(); }
    public int getLastVisiblePosition() { return rows.lastPosition(); }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int width = MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED
            ? getSuggestedMinimumWidth() : MeasureSpec.getSize(widthMeasureSpec);
        int height = MeasureSpec.getSize(heightMeasureSpec);
        if (MeasureSpec.getMode(heightMeasureSpec) != MeasureSpec.EXACTLY) {
            int limit = MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.AT_MOST ? height : Integer.MAX_VALUE / 2;
            height = rows.measureAlong(width, height, limit);
        }
        setMeasuredDimension(width, height);
    }

    @Override protected void onLayout(boolean changed, int l, int t, int r, int b) { rows.layout(r - l, b - t); }
    @Override public boolean canScrollVertically(int direction) { return rows.canScroll(direction); }
    @Override public boolean onDesktopScroll(int dx, int dy) { return dy != 0 && rows.scrollBy(dy); }

    @Override
    protected void dispatchDraw(Canvas canvas) {
        super.dispatchDraw(canvas);
        if (divider == null || dividerHeight <= 0) {
            return;
        }
        for (View child : children) {
            if (rows.positionOf(child) < getCount() - 1) {
                divider.setBounds(mPaddingLeft, child.getBottom(), getWidth() - mPaddingRight, child.getBottom() + dividerHeight);
                divider.draw(canvas);
            }
        }
    }

    // ---- touch: a row that does not take the touch itself is clicked by the list ----

    private View pressedRow;

    private View rowAt(MotionEvent event) {
        for (View child : children) {
            if (event.getY() >= child.getTop() && event.getY() < child.getBottom()) {
                return child;
            }
        }
        return null;
    }

    @Override
    public boolean onInterceptTouchEvent(MotionEvent ev) {
        if (ev.getActionMasked() == MotionEvent.ACTION_DOWN) {
            lastY = ev.getY();
            dragging = false;
        } else if (ev.getActionMasked() == MotionEvent.ACTION_MOVE) {
            dragging = Math.abs(ev.getY() - lastY) > 8f * getResources().getDisplayMetrics().density;
            lastY = dragging ? ev.getY() : lastY;
        }
        return dragging;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                press(rowAt(event));
                return true;
            case MotionEvent.ACTION_MOVE:
                if (dragging || onInterceptTouchEvent(event)) {
                    press(null);
                    rows.scrollBy(Math.round(lastY - event.getY()));
                    lastY = event.getY();
                }
                return true;
            case MotionEvent.ACTION_UP:
                View row = pressedRow;
                press(null);
                int position = row != null && row == rowAt(event) ? rows.positionOf(row) : -1;
                if (position >= 0 && adapter.isEnabled(position)) {
                    performItemClick(row, position, adapter.getItemId(position));
                }
                return true;
            default:
                press(null);
                return true;
        }
    }

    private void press(View row) {
        if (pressedRow != null) {
            pressedRow.setPressed(false);
            pressedRow.setForeground(null);
        }
        pressedRow = row;
        if (row != null) {
            row.setForeground(new RippleDrawable(ColorStateList.valueOf(DesktopTheme.RIPPLE), null, new ColorDrawable(Color.WHITE)));
            row.setPressed(true);
        }
    }
}
