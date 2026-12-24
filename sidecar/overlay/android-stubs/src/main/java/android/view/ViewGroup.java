package android.view;

import android.content.Context;
import android.content.res.DesktopAttributes;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Rect;
import android.util.AttributeSet;
import android.view.animation.Animation;
import android.view.animation.Transformation;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

/**
 * Overlay of the pinned {@code ViewGroup} stub: measures, draws, touches and focuses its children by
 * Android's rules (ported from AOSP's {@code ViewGroup}, Apache License 2.0).
 */
@android.annotation.Implemented
public abstract class ViewGroup extends View implements ViewParent, ViewManager {
    public static final int FOCUS_BEFORE_DESCENDANTS = 0x20000;
    public static final int FOCUS_AFTER_DESCENDANTS = 0x40000;
    public static final int FOCUS_BLOCK_DESCENDANTS = 0x60000;

    public static class LayoutParams {
        public static final int FILL_PARENT = -1;
        public static final int MATCH_PARENT = -1;
        public static final int WRAP_CONTENT = -2;

        public int width = MATCH_PARENT;
        public int height = WRAP_CONTENT;

        public LayoutParams() {}

        public LayoutParams(int width, int height) {
            this.width = width;
            this.height = height;
        }

        public LayoutParams(LayoutParams source) {
            if (source != null) {
                width = source.width;
                height = source.height;
            }
        }

        public LayoutParams(Context c, AttributeSet attrs) {
            DesktopAttributes values = DesktopAttributes.Companion.of(attrs, c);
            if (values != null) {
                Integer w = values.layoutSize("layout_width");
                Integer h = values.layoutSize("layout_height");
                width = w != null ? w : WRAP_CONTENT;
                height = h != null ? h : WRAP_CONTENT;
            }
        }
    }

    public static class MarginLayoutParams extends LayoutParams {
        public int topMargin = 0;
        public int bottomMargin = 0;
        public int leftMargin = 0;
        public int rightMargin = 0;

        public MarginLayoutParams() {}

        public MarginLayoutParams(int width, int height) {
            super(width, height);
        }

        public MarginLayoutParams(LayoutParams source) {
            super(source);
            if (source instanceof MarginLayoutParams) {
                copyMargins((MarginLayoutParams) source);
            }
        }

        public MarginLayoutParams(MarginLayoutParams source) {
            super(source);
            if (source != null) {
                copyMargins(source);
            }
        }

        public MarginLayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
            DesktopAttributes values = DesktopAttributes.Companion.of(attrs, c);
            if (values == null) {
                return;
            }
            Integer all = values.size("layout_margin");
            if (all != null) {
                setMargins(all, all, all, all);
                return;
            }
            leftMargin = first(values, "layout_marginStart", "layout_marginHorizontal", "layout_marginLeft");
            rightMargin = first(values, "layout_marginEnd", "layout_marginHorizontal", "layout_marginRight");
            topMargin = first(values, "layout_marginVertical", "layout_marginTop", "layout_marginTop");
            bottomMargin = first(values, "layout_marginVertical", "layout_marginBottom", "layout_marginBottom");
        }

        private static int first(DesktopAttributes values, String... names) {
            for (String name : names) {
                Integer value = values.size(name);
                if (value != null) {
                    return value;
                }
            }
            return 0;
        }

        private void copyMargins(MarginLayoutParams source) {
            setMargins(source.leftMargin, source.topMargin, source.rightMargin, source.bottomMargin);
        }

        public void setMargins(int left, int top, int right, int bottom) {
            leftMargin = left;
            topMargin = top;
            rightMargin = right;
            bottomMargin = bottom;
        }

        public void setMarginsRelative(int start, int top, int end, int bottom) { setMargins(start, top, end, bottom); }
        public void setMarginStart(int start) { leftMargin = start; }
        public void setMarginEnd(int end) { rightMargin = end; }
        public int getMarginStart() { return leftMargin; }
        public int getMarginEnd() { return rightMargin; }
        public boolean isMarginRelative() { return false; }
    }

    /** The views in here, first drawn first. The pinned stub's field; Android has no such one. */
    public final List<View> children = new ArrayList<>();
    private Runnable hierarchyChanged;

    private boolean clipChildren = true;
    private boolean clipToPadding = true;
    private int descendantFocusability = FOCUS_BEFORE_DESCENDANTS;
    private boolean interceptRefused = false;
    /** The child that took the touch going on now. */
    private View touched;

    public ViewGroup() {
        this(null);
    }

    public ViewGroup(Context context) {
        this(context, (AttributeSet) null);
    }

    public ViewGroup(Context context, Object attrs) {
        this(context, attrs instanceof AttributeSet ? (AttributeSet) attrs : null);
    }

    public ViewGroup(Context context, AttributeSet attrs) {
        super(context);
        applyDefaultStyle(getResources().getDisplayMetrics().density);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            applyViewAttributes(values);
            Boolean clip = values.flag("clipChildren");
            clipChildren = clip == null || clip;
            Boolean padding = values.flag("clipToPadding");
            clipToPadding = padding == null || padding;
            Integer focus = values.number("descendantFocusability");
            if (focus != null && focus >= 0 && focus <= 2) {
                descendantFocusability = FOCUS_BEFORE_DESCENDANTS * (focus + 1);
            }
        }
    }

    public ViewGroup(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    /** Desktop: called after a view was added or removed. */
    public final void setOnHierarchyChange(Runnable changed) { hierarchyChanged = changed; }

    private void hierarchyChanged() {
        if (hierarchyChanged != null) {
            hierarchyChanged.run();
        }
    }

    /** The look and behaviour the app's theme gives this widget before the layout changes them. */
    protected void applyDefaultStyle(float density) {}

    // ---- children ----

    protected LayoutParams generateDefaultLayoutParams() {
        return new LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT);
    }

    public LayoutParams generateLayoutParams(AttributeSet attrs) { return new LayoutParams(getContext(), attrs); }
    protected LayoutParams generateLayoutParams(LayoutParams p) { return p; }
    protected boolean checkLayoutParams(LayoutParams p) { return p != null; }

    public void addView(View child) { addView(child, -1); }

    public void addView(View child, int index) {
        if (child == null) {
            throw new IllegalArgumentException("Cannot add a null child view to a ViewGroup");
        }
        LayoutParams params = child.getLayoutParams();
        addView(child, index, params != null ? params : generateDefaultLayoutParams());
    }

    public void addView(View child, int width, int height) {
        LayoutParams params = generateDefaultLayoutParams();
        params.width = width;
        params.height = height;
        addView(child, -1, params);
    }

    @Override
    public void addView(View child, LayoutParams params) { addView(child, -1, params); }

    public void addView(View child, int index, LayoutParams params) {
        if (child == null) {
            throw new IllegalArgumentException("Cannot add a null child view to a ViewGroup");
        }
        if (child.getParent() != null) {
            throw new IllegalStateException(
                "The specified child already has a parent. You must call removeView() on the child's parent first.");
        }
        child.mLayoutParams = checkLayoutParams(params) ? params : generateLayoutParams(params);
        children.add(index < 0 || index > children.size() ? children.size() : index, child);
        child.setParent(this);
        child.forceLayout();
        if (isAttachedToWindow()) {
            child.dispatchAttached(true);
        }
        onViewAdded(child);
        hierarchyChanged();
        requestLayout();
    }

    protected boolean addViewInLayout(View child, int index, LayoutParams params) {
        addView(child, index, params);
        return true;
    }

    public void onViewAdded(View child) {}
    public void onViewRemoved(View child) {}

    @Override
    public void updateViewLayout(View view, LayoutParams params) { view.setLayoutParams(params); }

    @Override
    public void removeView(View child) {
        int index = children.indexOf(child);
        if (index >= 0) {
            removeViewAt(index);
        }
    }

    public void removeViewAt(int index) {
        View child = children.get(index);
        if (child.hasFocus()) {
            child.clearFocus();
        }
        if (touched == child) {
            touched = null;
        }
        children.remove(index);
        child.dispatchAttached(false);
        child.setParent(null);
        onViewRemoved(child);
        hierarchyChanged();
        requestLayout();
    }

    public void removeViews(int start, int count) {
        for (int i = 0; i < count; i++) {
            removeViewAt(start);
        }
    }

    public void removeViewInLayout(View view) { removeView(view); }

    public void removeAllViews() {
        while (!children.isEmpty()) {
            removeViewAt(children.size() - 1);
        }
    }

    public void removeAllViewsInLayout() { removeAllViews(); }
    public int getChildCount() { return children.size(); }
    public View getChildAt(int index) { return index >= 0 && index < children.size() ? children.get(index) : null; }
    public int indexOfChild(View child) { return children.indexOf(child); }

    @Override
    public void bringChildToFront(View child) {
        if (children.remove(child)) {
            children.add(child);
            requestLayout();
        }
    }

    @Override
    protected View findViewTraversal(int targetId) {
        if (targetId == getId()) {
            return this;
        }
        for (View child : children) {
            View found = child.findViewTraversal(targetId);
            if (found != null) {
                return found;
            }
        }
        return null;
    }

    @Override
    protected View findTagged(Object wanted) {
        if (wanted.equals(getTag())) {
            return this;
        }
        for (View child : children) {
            View found = child.findTagged(wanted);
            if (found != null) {
                return found;
            }
        }
        return null;
    }

    @Override
    void dispatchAttached(boolean nowAttached) {
        super.dispatchAttached(nowAttached);
        for (View child : new ArrayList<>(children)) {
            child.dispatchAttached(nowAttached);
        }
    }

    @Override
    protected void dispatchSetSelected(boolean selected) {
        for (View child : children) {
            child.setSelected(selected);
        }
    }

    /** Pressing a row shows on the texts in it, but not on buttons of their own. */
    @Override
    protected void dispatchSetPressed(boolean pressed) {
        for (View child : children) {
            if (!pressed || !child.isClickable() && !child.isLongClickable()) {
                child.setPressed(pressed);
            }
        }
    }

    public void setMotionEventSplittingEnabled(boolean split) {}
    public void setLayoutTransition(Object transition) {}
    public void setAddStatesFromChildren(boolean addsStates) {}
    public void setTransitionGroup(boolean isTransitionGroup) {}

    // ---- measuring ----

    @Override
    protected abstract void onLayout(boolean changed, int l, int t, int r, int b);

    protected void measureChildren(int widthMeasureSpec, int heightMeasureSpec) {
        for (View child : children) {
            if (child.getVisibility() != GONE) {
                measureChild(child, widthMeasureSpec, heightMeasureSpec);
            }
        }
    }

    protected void measureChild(View child, int parentWidthMeasureSpec, int parentHeightMeasureSpec) {
        LayoutParams lp = child.getLayoutParams();
        child.measure(getChildMeasureSpec(parentWidthMeasureSpec, mPaddingLeft + mPaddingRight, lp.width),
            getChildMeasureSpec(parentHeightMeasureSpec, mPaddingTop + mPaddingBottom, lp.height));
    }

    protected void measureChildWithMargins(View child, int parentWidthMeasureSpec, int widthUsed,
            int parentHeightMeasureSpec, int heightUsed) {
        MarginLayoutParams lp = (MarginLayoutParams) child.getLayoutParams();
        int width = mPaddingLeft + mPaddingRight + lp.leftMargin + lp.rightMargin + widthUsed;
        int height = mPaddingTop + mPaddingBottom + lp.topMargin + lp.bottomMargin + heightUsed;
        child.measure(getChildMeasureSpec(parentWidthMeasureSpec, width, lp.width),
            getChildMeasureSpec(parentHeightMeasureSpec, height, lp.height));
    }

    /** What a child may be, given what this group may be and what the child asked for. */
    public static int getChildMeasureSpec(int spec, int padding, int childDimension) {
        int mode = MeasureSpec.getMode(spec);
        int size = Math.max(0, MeasureSpec.getSize(spec) - padding);
        if (childDimension >= 0) {
            return MeasureSpec.makeMeasureSpec(childDimension, MeasureSpec.EXACTLY);
        }
        if (mode == MeasureSpec.UNSPECIFIED) {
            return MeasureSpec.makeMeasureSpec(size, MeasureSpec.UNSPECIFIED);
        }
        boolean exact = childDimension == LayoutParams.MATCH_PARENT && mode == MeasureSpec.EXACTLY;
        return MeasureSpec.makeMeasureSpec(size, exact ? MeasureSpec.EXACTLY : MeasureSpec.AT_MOST);
    }

    // ---- drawing ----

    public void setClipChildren(boolean clipChildren) {
        this.clipChildren = clipChildren;
        invalidate();
    }

    public boolean getClipChildren() { return clipChildren; }

    public void setClipToPadding(boolean clipToPadding) {
        this.clipToPadding = clipToPadding;
        invalidate();
    }

    public boolean getClipToPadding() { return clipToPadding; }

    /** The children from the back to the front: higher ones last, else in the order they were added. */
    private List<View> byHeight() {
        boolean flat = true;
        for (View child : children) {
            flat &= child.getZ() == 0f;
        }
        List<View> ordered = new ArrayList<>(children);
        if (!flat) {
            ordered.sort(Comparator.comparingDouble(View::getZ));
        }
        return ordered;
    }

    @Override
    protected void dispatchDraw(Canvas canvas) {
        int saved = canvas.save();
        if (clipToPadding && (mPaddingLeft | mPaddingTop | mPaddingRight | mPaddingBottom) != 0) {
            canvas.clipRect(getScrollX() + mPaddingLeft, getScrollY() + mPaddingTop,
                getScrollX() + getWidth() - mPaddingRight, getScrollY() + getHeight() - mPaddingBottom);
        }
        long now = System.currentTimeMillis();
        for (View child : byHeight()) {
            drawChild(canvas, child, now);
        }
        canvas.restoreToCount(saved);
    }

    protected boolean drawChild(Canvas canvas, View child, long drawingTime) {
        Animation animation = child.getAnimation();
        if (child.getVisibility() != VISIBLE && animation == null) {
            return false;
        }
        float alpha = child.getAlpha();
        int saved = canvas.save();
        if (animation != null) {
            Transformation moved = animation.current();
            Matrix around = new Matrix();
            around.setTranslate(-child.getLeft(), -child.getTop());
            around.postConcat(moved.getMatrix());
            around.postTranslate(child.getLeft(), child.getTop());
            canvas.concat(around);
            alpha *= moved.getAlpha();
        }
        if (alpha > 0f) {
            canvas.concat(child.toParent());
            drawPlaced(canvas, child, alpha);
        }
        canvas.restoreToCount(saved);
        return animation != null;
    }

    /** Draws the child on a canvas that starts at its corner. */
    private void drawPlaced(Canvas canvas, View child, float alpha) {
        if (child.getZ() > 0f && child.getBackground() != null) {
            canvas.drawShadow(child.outline(), child.getZ(), alpha);
        }
        if (alpha < 1f) {
            canvas.saveLayerAlpha(0f, 0f, child.getWidth(), child.getHeight(), Math.round(alpha * 255f));
        }
        if (clipChildren) {
            canvas.clipRect(0, 0, child.getWidth(), child.getHeight());
        }
        if (child.getClipToOutline()) {
            canvas.clipPath(child.outline());
        }
        child.draw(canvas);
    }

    // ---- touch ----

    public boolean onInterceptTouchEvent(MotionEvent ev) { return false; }

    @Override
    public void requestDisallowInterceptTouchEvent(boolean disallowIntercept) {
        interceptRefused = disallowIntercept;
        if (getParent() != null) {
            getParent().requestDisallowInterceptTouchEvent(disallowIntercept);
        }
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        if (event == null) {
            return false;
        }
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            touched = null;
            interceptRefused = false;
        }
        boolean mayIntercept = action == MotionEvent.ACTION_DOWN || touched != null;
        boolean intercepted = mayIntercept && !interceptRefused && onInterceptTouchEvent(event);
        if (intercepted && touched != null) {
            sendTo(touched, event, MotionEvent.ACTION_CANCEL);
            touched = null;
            return true;
        }
        if (action == MotionEvent.ACTION_DOWN && !intercepted) {
            touched = offerDown(event);
        }
        boolean handled = touched != null
            ? action == MotionEvent.ACTION_DOWN || sendTo(touched, event, action)
            : super.dispatchTouchEvent(event);
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
            touched = null;
        }
        return handled;
    }

    /** The front-most child under the point that wants the touch; it has already got it. */
    private View offerDown(MotionEvent event) {
        List<View> ordered = byHeight();
        for (int i = ordered.size() - 1; i >= 0; i--) {
            View child = ordered.get(i);
            float[] point = pointIn(child, event);
            if (child.getVisibility() == VISIBLE && point != null && child.contains(point[0], point[1])
                    && sendTo(child, event, MotionEvent.ACTION_DOWN)) {
                return child;
            }
        }
        return null;
    }

    private boolean sendTo(View child, MotionEvent event, int action) {
        float[] point = pointIn(child, event);
        if (point == null) {
            return false;
        }
        return child.dispatchTouchEvent(event.moved(action, point[0], point[1]));
    }

    /** Where the event is in the child's own coordinates; {@code null} when the child is scaled to nothing. */
    private float[] pointIn(View child, MotionEvent event) {
        Matrix back = new Matrix();
        if (!child.toParent().invert(back)) {
            return null;
        }
        float[] point = {event.getX() + getScrollX(), event.getY() + getScrollY()};
        back.mapPoints(point);
        return point;
    }

    /** Desktop: the views under a point, outermost first, for the mouse's hover and wheel. */
    public void collectUnder(float x, float y, List<View> into) {
        into.add(this);
        MotionEvent at = MotionEvent.obtain(0L, 0L, MotionEvent.ACTION_MOVE, x, y, 0);
        List<View> ordered = byHeight();
        for (int i = ordered.size() - 1; i >= 0; i--) {
            View child = ordered.get(i);
            float[] point = pointIn(child, at);
            if (child.getVisibility() != VISIBLE || point == null || !child.contains(point[0], point[1])) {
                continue;
            }
            if (child instanceof ViewGroup) {
                ((ViewGroup) child).collectUnder(point[0], point[1], into);
            } else {
                into.add(child);
            }
            return;
        }
    }

    // ---- focus and keys ----

    public int getDescendantFocusability() { return descendantFocusability; }
    public void setDescendantFocusability(int focusability) { descendantFocusability = focusability; }

    @Override
    public boolean requestFocus(int direction, Rect previouslyFocusedRect) {
        switch (descendantFocusability) {
            case FOCUS_BLOCK_DESCENDANTS:
                return super.requestFocus(direction, previouslyFocusedRect);
            case FOCUS_AFTER_DESCENDANTS:
                return onRequestFocusInDescendants(direction, previouslyFocusedRect)
                    || super.requestFocus(direction, previouslyFocusedRect);
            default:
                return super.requestFocus(direction, previouslyFocusedRect)
                    || onRequestFocusInDescendants(direction, previouslyFocusedRect);
        }
    }

    protected boolean onRequestFocusInDescendants(int direction, Rect previouslyFocusedRect) {
        boolean forward = (direction & FOCUS_FORWARD) != 0;
        for (int i = 0; i < children.size(); i++) {
            View child = children.get(forward ? i : children.size() - 1 - i);
            if (child.getVisibility() == VISIBLE && child.requestFocus(direction, previouslyFocusedRect)) {
                return true;
            }
        }
        return false;
    }

    @Override
    public void requestChildFocus(View child, View focused) {
        if (getParent() != null) {
            getParent().requestChildFocus(this, focused);
        }
    }

    @Override
    public boolean hasFocus() { return findFocus() != null; }

    public View getFocusedChild() {
        for (View child : children) {
            if (child.hasFocus()) {
                return child;
            }
        }
        return null;
    }

    @Override
    public View findFocus() {
        if (isFocused()) {
            return this;
        }
        View child = getFocusedChild();
        return child != null ? child.findFocus() : null;
    }

    /** The focused view first; what it does not use goes to the groups around it. */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        View child = isFocused() ? null : getFocusedChild();
        if (child != null) {
            return child.dispatchKeyEvent(event);
        }
        return super.dispatchKeyEvent(event);
    }

    @Override
    public boolean isLayoutRequested() { return super.isLayoutRequested(); }
}
