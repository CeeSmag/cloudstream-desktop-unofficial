package com.google.android.material.bottomsheet;

import android.content.Context;
import android.view.DesktopTicker;
import android.view.MotionEvent;
import android.view.View;
import android.widget.FrameLayout;

/**
 * Holds a bottom sheet where its {@link BottomSheetBehavior} wants it and lets the viewer drag it:
 * the part of Material's {@code CoordinatorLayout} a sheet needs.
 */
final class SheetParent extends FrameLayout {
    private static final long SETTLE_MILLIS = 200L;

    private final BottomSheetBehavior<FrameLayout> behavior;
    private float lastY = 0f;
    private boolean dragging = false;
    /** How far below its place the sheet is while it is dragged or settles. */
    private int moved = 0;
    private DesktopTicker settling;

    SheetParent(Context context, BottomSheetBehavior<FrameLayout> behavior) {
        super(context);
        this.behavior = behavior;
        behavior.setOnChanged(this::settle);
    }

    private View sheet() { return getChildAt(1); }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
        View sheet = sheet();
        int max = behavior.getMaxWidth();
        if (sheet != null && max > 0 && sheet.getMeasuredWidth() > max) {
            sheet.measure(MeasureSpec.makeMeasureSpec(max, MeasureSpec.EXACTLY),
                getChildMeasureSpec(heightMeasureSpec, 0, sheet.getLayoutParams().height));
        }
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        super.onLayout(changed, l, t, r, b);
        place();
    }

    /** How far from the top the sheet belongs in its state. */
    private int restingTop() {
        return behavior.topFor(behavior.getState(), getWidth(), getHeight(), sheet().getMeasuredHeight());
    }

    private void place() {
        View sheet = sheet();
        if (sheet != null) {
            sheet.offsetTopAndBottom(restingTop() + moved - sheet.getTop());
        }
    }

    /** The behavior's state is another one: glide there. */
    private void settle() {
        View sheet = sheet();
        if (sheet == null || !isAttachedToWindow() || getHeight() == 0) {
            requestLayout();
            return;
        }
        int from = sheet.getTop() - restingTop();
        if (settling != null) {
            settling.stop();
        }
        settling = DesktopTicker.start(SETTLE_MILLIS, done -> {
            float left = 1f - done;
            moved = Math.round(from * left * left);
            place();
            invalidate();
        });
    }

    @Override
    public boolean onInterceptTouchEvent(MotionEvent ev) {
        View sheet = sheet();
        if (ev.getActionMasked() == MotionEvent.ACTION_DOWN) {
            lastY = ev.getY();
            dragging = false;
            return false;
        }
        if (ev.getActionMasked() != MotionEvent.ACTION_MOVE || !behavior.isDraggable() || sheet == null || lastY < sheet.getTop()) {
            return dragging;
        }
        float by = ev.getY() - lastY;
        if (Math.abs(by) > 8f * getResources().getDisplayMetrics().density && !scrollsItself(sheet, by < 0 ? 1 : -1)) {
            dragging = true;
            lastY = ev.getY();
        }
        return dragging;
    }

    /** Whether something in the sheet still scrolls that way; a sheet not fully open opens first. */
    private boolean scrollsItself(View view, int direction) {
        if (direction > 0 && behavior.getState() == BottomSheetBehavior.STATE_COLLAPSED && restingTop() > openTop()) {
            return false;
        }
        return anyScrolls(view, direction);
    }

    private static boolean anyScrolls(View view, int direction) {
        if (view.canScrollVertically(direction)) {
            return true;
        }
        if (view instanceof android.view.ViewGroup) {
            for (View child : ((android.view.ViewGroup) view).children) {
                if (child.getVisibility() == VISIBLE && anyScrolls(child, direction)) {
                    return true;
                }
            }
        }
        return false;
    }

    private int openTop() {
        return behavior.topFor(BottomSheetBehavior.STATE_EXPANDED, getWidth(), getHeight(), sheet().getMeasuredHeight());
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (!dragging && !onInterceptTouchEvent(event)) {
            return super.onTouchEvent(event);
        }
        if (event.getActionMasked() == MotionEvent.ACTION_MOVE) {
            drag(Math.round(event.getY() - lastY));
            lastY = event.getY();
        } else if (event.getActionMasked() == MotionEvent.ACTION_UP || event.getActionMasked() == MotionEvent.ACTION_CANCEL) {
            dragging = false;
            behavior.release(sheet().getTop(), getWidth(), getHeight(), sheet().getMeasuredHeight());
            settle();
        }
        return true;
    }

    private void drag(int by) {
        int lowest = behavior.isHideable() ? getHeight() : Math.max(restingTop(), openTop());
        int top = Math.max(openTop(), Math.min(lowest, sheet().getTop() + by));
        moved = top - restingTop();
        place();
        behavior.slid(sheet(), top, getWidth(), getHeight(), sheet().getMeasuredHeight());
        invalidate();
    }

    /** The wheel over a sheet that is only half open opens it before anything in it scrolls. */
    @Override
    public boolean onDesktopScrollFirst(int dx, int dy) {
        if (dy > 0 && behavior.isDraggable() && sheet() != null && restingTop() > openTop()) {
            behavior.setState(BottomSheetBehavior.STATE_EXPANDED);
            return true;
        }
        return false;
    }
}
