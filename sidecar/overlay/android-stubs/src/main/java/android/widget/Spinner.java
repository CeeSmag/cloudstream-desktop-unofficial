package android.widget;

import android.app.AlertDialog;
import android.content.Context;
import android.content.res.DesktopAttributes;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.WidgetDrawable;
import android.util.AttributeSet;
import android.view.DropDown;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;

/** Overlay of the pinned {@code Spinner} stub: shows the chosen row and opens the list of all. */
@android.annotation.Implemented
public class Spinner extends AdapterView<SpinnerAdapter> {
    public static final int MODE_DIALOG = 0;
    public static final int MODE_DROPDOWN = 1;

    private SpinnerAdapter adapter;
    private int selected = INVALID_POSITION;
    private int told = INVALID_POSITION;
    private int mode;
    private CharSequence prompt;
    private Drawable popupBackground;
    private int gravity = Gravity.CENTER;

    public Spinner() {
        this(null);
    }

    public Spinner(Context context) {
        this(context, null, 0, MODE_DROPDOWN);
    }

    public Spinner(Context context, int mode) {
        this(context, null, 0, mode);
    }

    public Spinner(Context context, AttributeSet attrs) {
        this(context, attrs, 0, -1);
    }

    public Spinner(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs, defStyleAttr, -1);
    }

    public Spinner(Context context, AttributeSet attrs, int defStyleAttr, int mode) {
        super(context, attrs);
        setFocusable(true);
        setClickable(true);
        this.mode = mode;
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            read(values);
        }
        if (this.mode < 0) {
            this.mode = MODE_DROPDOWN;
        }
    }

    @Override
    protected void applyDefaultStyle(float density) {
        setBackground(new WidgetDrawable(WidgetDrawable.Kind.SPINNER, density));
    }

    private void read(DesktopAttributes values) {
        Integer wanted = values.number("spinnerMode");
        mode = mode < 0 && wanted != null ? wanted : mode;
        prompt = values.text("prompt");
        popupBackground = values.drawable("popupBackground");
        Integer place = values.number("gravity");
        gravity = place != null ? place : gravity;
        int entries = values.resourceId("entries");
        if (entries != 0) {
            CharSequence[] texts = getResources().getTextArray(entries);
            ArrayAdapter<CharSequence> rows = new ArrayAdapter<>(getContext(), android.R.layout.simple_spinner_item, texts);
            rows.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
            setAdapter(rows);
        }
    }

    @Override public SpinnerAdapter getAdapter() { return adapter; }

    @Override
    public void setAdapter(SpinnerAdapter adapter) {
        this.adapter = adapter;
        watch(adapter);
        selected = adapter != null && adapter.getCount() > 0 ? 0 : INVALID_POSITION;
        told = INVALID_POSITION;
        fill();
    }

    @Override
    protected void dataChanged() {
        int count = getCount();
        selected = count == 0 ? INVALID_POSITION : Math.max(0, Math.min(selected, count - 1));
        fill();
    }

    /** Shows the chosen row and, like Android, tells the listener a moment later. */
    private void fill() {
        View old = getChildAt(0);
        removeAllViews();
        if (selected >= 0) {
            View row = adapter.getView(selected, old, this);
            ViewGroup.LayoutParams params = row.getLayoutParams();
            addView(row, params != null ? params
                : new ViewGroup.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        }
        requestLayout();
        post(this::tell);
    }

    private void tell() {
        if (told == selected) {
            return;
        }
        told = selected;
        OnItemSelectedListener listener = getOnItemSelectedListener();
        if (listener != null && selected >= 0) {
            listener.onItemSelected(this, getChildAt(0), selected, getItemIdAtPosition(selected));
        } else if (listener != null) {
            listener.onNothingSelected(this);
        }
    }

    @Override
    public void setOnItemSelectedListener(OnItemSelectedListener listener) {
        super.setOnItemSelectedListener(listener);
        told = INVALID_POSITION;
        post(this::tell);
    }

    @Override
    public void setSelection(int position) {
        if (position != selected && position >= 0 && position < getCount()) {
            selected = position;
            fill();
        }
    }

    public void setSelection(int position, boolean animate) { setSelection(position); }
    @Override public int getSelectedItemPosition() { return selected; }
    public View getSelectedView() { return getChildAt(0); }
    public void setPrompt(CharSequence prompt) { this.prompt = prompt; }
    public CharSequence getPrompt() { return prompt; }
    public void setPopupBackgroundDrawable(Drawable background) { popupBackground = background; }
    public void setPopupBackgroundResource(int resId) { popupBackground = getResources().getDrawable(resId, null); }
    public Drawable getPopupBackground() { return popupBackground; }
    public void setDropDownWidth(int pixels) {}
    public void setDropDownVerticalOffset(int pixels) {}
    public void setDropDownHorizontalOffset(int pixels) {}

    public void setGravity(int gravity) {
        this.gravity = gravity;
        requestLayout();
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        View row = getChildAt(0);
        int across = getPaddingLeft() + getPaddingRight();
        int down = getPaddingTop() + getPaddingBottom();
        int width = 0;
        int height = 0;
        if (row != null) {
            measureChild(row, widthMeasureSpec, heightMeasureSpec);
            width = Math.max(row.getMeasuredWidth(), widestRow());
            height = row.getMeasuredHeight();
        }
        width = Math.max(width + across, getSuggestedMinimumWidth());
        height = Math.max(height + down, getSuggestedMinimumHeight());
        setMeasuredDimension(resolveSize(width, widthMeasureSpec), resolveSize(height, heightMeasureSpec));
        if (row != null) {
            measureChild(row, MeasureSpec.makeMeasureSpec(getMeasuredWidth(), MeasureSpec.AT_MOST), heightMeasureSpec);
        }
    }

    /** The spinner does not change its width with every choice: it fits the widest of the first rows. */
    private int widestRow() {
        int widest = 0;
        View reuse = null;
        int open = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED);
        for (int i = Math.max(0, selected - 7); i < Math.min(getCount(), selected + 8); i++) {
            reuse = adapter.getView(i, reuse == getChildAt(0) ? null : reuse, this);
            reuse.measure(open, open);
            widest = Math.max(widest, reuse.getMeasuredWidth());
        }
        return widest;
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        View row = getChildAt(0);
        if (row == null) {
            return;
        }
        int spareX = r - l - getPaddingLeft() - getPaddingRight() - row.getMeasuredWidth();
        int spareY = b - t - getPaddingTop() - getPaddingBottom() - row.getMeasuredHeight();
        int across = gravity & Gravity.HORIZONTAL_GRAVITY_MASK;
        int left = getPaddingLeft() + (across == Gravity.RIGHT ? spareX : 0);
        int top = getPaddingTop() + spareY / 2;
        row.layout(left, top, left + row.getMeasuredWidth(), top + row.getMeasuredHeight());
    }

    /** The row itself is not clicked: the whole spinner is. */
    @Override public boolean onInterceptTouchEvent(android.view.MotionEvent ev) { return true; }

    @Override
    public boolean performClick() {
        playSoundEffect(0);
        open();
        return true;
    }

    private void open() {
        if (adapter == null || getCount() == 0) {
            return;
        }
        ListAdapter rows = new DropDownRows(adapter);
        if (mode == MODE_DIALOG) {
            new AlertDialog.Builder(getContext()).setTitle(prompt)
                .setSingleChoiceItems(rows, selected, (dialog, which) -> {
                    choose(which);
                    dialog.dismiss();
                }).show();
            return;
        }
        DropDown.show(this, rows, selected, popupBackground, this::choose);
    }

    private void choose(int position) {
        setSelection(position);
        if (getOnItemClickListener() != null) {
            performItemClick(null, position, getItemIdAtPosition(position));
        }
    }

    /** The adapter's drop-down rows as the rows of a list. */
    private static final class DropDownRows extends BaseAdapter {
        private final SpinnerAdapter own;

        DropDownRows(SpinnerAdapter own) {
            this.own = own;
        }

        @Override public int getCount() { return own.getCount(); }
        @Override public Object getItem(int position) { return own.getItem(position); }
        @Override public long getItemId(int position) { return own.getItemId(position); }

        @Override
        public View getView(int position, View convertView, ViewGroup parent) {
            return own.getDropDownView(position, convertView, parent);
        }
    }
}
