package android.widget;

import android.content.Context;
import android.content.res.DesktopAttributes;
import android.util.AttributeSet;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * Views placed next to each other or at the edges, by rules. Follows AOSP's {@code RelativeLayout}
 * (Apache License 2.0): first where everyone is from side to side, then from top to bottom.
 */
@android.annotation.Implemented
public class RelativeLayout extends ViewGroup {
    public static final int TRUE = -1;
    public static final int LEFT_OF = 0;
    public static final int RIGHT_OF = 1;
    public static final int ABOVE = 2;
    public static final int BELOW = 3;
    public static final int ALIGN_BASELINE = 4;
    public static final int ALIGN_LEFT = 5;
    public static final int ALIGN_TOP = 6;
    public static final int ALIGN_RIGHT = 7;
    public static final int ALIGN_BOTTOM = 8;
    public static final int ALIGN_PARENT_LEFT = 9;
    public static final int ALIGN_PARENT_TOP = 10;
    public static final int ALIGN_PARENT_RIGHT = 11;
    public static final int ALIGN_PARENT_BOTTOM = 12;
    public static final int CENTER_IN_PARENT = 13;
    public static final int CENTER_HORIZONTAL = 14;
    public static final int CENTER_VERTICAL = 15;
    public static final int START_OF = 16;
    public static final int END_OF = 17;
    public static final int ALIGN_START = 18;
    public static final int ALIGN_END = 19;
    public static final int ALIGN_PARENT_START = 20;
    public static final int ALIGN_PARENT_END = 21;
    private static final int VERBS = 22;
    /** A side a child has no rule for. */
    private static final int OPEN = Integer.MIN_VALUE;

    private int gravity = Gravity.START | Gravity.TOP;

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        private static final String[] NAMES = {
            "layout_toLeftOf", "layout_toRightOf", "layout_above", "layout_below", "layout_alignBaseline",
            "layout_alignLeft", "layout_alignTop", "layout_alignRight", "layout_alignBottom",
            "layout_alignParentLeft", "layout_alignParentTop", "layout_alignParentRight",
            "layout_alignParentBottom", "layout_centerInParent", "layout_centerHorizontal",
            "layout_centerVertical", "layout_toStartOf", "layout_toEndOf", "layout_alignStart",
            "layout_alignEnd", "layout_alignParentStart", "layout_alignParentEnd",
        };
        private final int[] rules = new int[VERBS];
        public boolean alignWithParent;
        int left;
        int top;
        int right;
        int bottom;

        public LayoutParams(int w, int h) {
            super(w, h);
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
            if (source instanceof LayoutParams) {
                System.arraycopy(((LayoutParams) source).rules, 0, rules, 0, VERBS);
            }
        }

        public LayoutParams(ViewGroup.MarginLayoutParams source) {
            this((ViewGroup.LayoutParams) source);
        }

        public LayoutParams(LayoutParams source) {
            this((ViewGroup.LayoutParams) source);
        }

        public LayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
            DesktopAttributes values = DesktopAttributes.Companion.of(attrs, c);
            for (int verb = 0; values != null && verb < VERBS; verb++) {
                int anchor = values.resourceId(NAMES[verb]);
                Boolean set = values.flag(NAMES[verb]);
                rules[verb] = anchor != 0 ? anchor : set != null && set ? TRUE : 0;
            }
        }

        public void addRule(int verb) { addRule(verb, TRUE); }
        public void addRule(int verb, int subject) { rules[verb] = subject; }
        public void removeRule(int verb) { rules[verb] = 0; }
        public int getRule(int verb) { return rules[verb]; }
        public int[] getRules() { return rules; }

        /** The rule for a side, or its start/end twin. */
        int either(int verb, int relative) { return rules[verb] != 0 ? rules[verb] : rules[relative]; }
    }

    public RelativeLayout() {}

    public RelativeLayout(Context context) {
        super(context);
    }

    public RelativeLayout(Context context, AttributeSet attrs) {
        super(context, attrs);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        Integer place = values != null ? values.number("gravity") : null;
        if (place != null) {
            setGravity(place);
        }
    }

    public RelativeLayout(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public int getGravity() { return gravity; }

    public void setGravity(int gravity) {
        this.gravity = gravity;
        requestLayout();
    }

    @Override
    protected ViewGroup.LayoutParams generateDefaultLayoutParams() {
        return new LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT);
    }

    @Override public LayoutParams generateLayoutParams(AttributeSet attrs) { return new LayoutParams(getContext(), attrs); }
    @Override protected ViewGroup.LayoutParams generateLayoutParams(ViewGroup.LayoutParams p) { return new LayoutParams(p); }
    @Override protected boolean checkLayoutParams(ViewGroup.LayoutParams p) { return p instanceof LayoutParams; }

    private static LayoutParams paramsOf(View child) { return (LayoutParams) child.getLayoutParams(); }

    private View anchor(int rule) {
        if (rule == 0 || rule == TRUE) {
            return null;
        }
        for (View child : children) {
            if (child.getId() == rule) {
                return child.getVisibility() == GONE ? null : child;
            }
        }
        return null;
    }

    /** Children after everything they are placed by; those that go round in circles come last. */
    private List<View> sorted(int... verbs) {
        List<View> done = new ArrayList<>();
        Set<View> open = new HashSet<>();
        for (View child : children) {
            visit(child, verbs, done, open);
        }
        done.removeIf(child -> child.getVisibility() == GONE);
        return done;
    }

    private void visit(View child, int[] verbs, List<View> done, Set<View> open) {
        if (done.contains(child) || !open.add(child)) {
            return;
        }
        for (int verb : verbs) {
            View before = anchor(paramsOf(child).rules[verb]);
            if (before != null) {
                visit(before, verbs, done, open);
            }
        }
        done.add(child);
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        boolean wrapWidth = MeasureSpec.getMode(widthMeasureSpec) != MeasureSpec.EXACTLY;
        boolean wrapHeight = MeasureSpec.getMode(heightMeasureSpec) != MeasureSpec.EXACTLY;
        int width = MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED ? -1
            : MeasureSpec.getSize(widthMeasureSpec);
        int height = MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.UNSPECIFIED ? -1
            : MeasureSpec.getSize(heightMeasureSpec);

        List<View> across = sorted(LEFT_OF, RIGHT_OF, ALIGN_LEFT, ALIGN_RIGHT, START_OF, END_OF, ALIGN_START, ALIGN_END);
        for (View child : across) {
            LayoutParams lp = paramsOf(child);
            sides(lp, width);
            child.measure(spec(lp.left, lp.right, lp.width, lp.leftMargin, lp.rightMargin, mPaddingLeft, mPaddingRight, width),
                height < 0 ? MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
                    : MeasureSpec.makeMeasureSpec(Math.max(0, height - mPaddingTop - mPaddingBottom),
                        lp.height == LayoutParams.MATCH_PARENT ? MeasureSpec.EXACTLY : MeasureSpec.AT_MOST));
            closeSides(lp, child.getMeasuredWidth(), width, wrapWidth);
        }
        int right = 0;
        int bottom = 0;
        for (View child : sorted(ABOVE, BELOW, ALIGN_BASELINE, ALIGN_TOP, ALIGN_BOTTOM)) {
            LayoutParams lp = paramsOf(child);
            ends(child, lp, height);
            int widthSpec = MeasureSpec.makeMeasureSpec(Math.max(0, lp.right - lp.left), MeasureSpec.EXACTLY);
            child.measure(widthSpec,
                spec(lp.top, lp.bottom, lp.height, lp.topMargin, lp.bottomMargin, mPaddingTop, mPaddingBottom, height));
            closeEnds(lp, child.getMeasuredHeight(), height, wrapHeight);
            right = Math.max(right, lp.right + lp.rightMargin);
            bottom = Math.max(bottom, lp.bottom + lp.bottomMargin);
        }
        int ownWidth = wrapWidth
            ? resolveSize(Math.max(right + mPaddingRight, getSuggestedMinimumWidth()), widthMeasureSpec) : width;
        int ownHeight = wrapHeight
            ? resolveSize(Math.max(bottom + mPaddingBottom, getSuggestedMinimumHeight()), heightMeasureSpec) : height;
        settle(ownWidth, ownHeight, wrapWidth, wrapHeight);
        setMeasuredDimension(ownWidth, ownHeight);
    }

    /** What the rules say about a child's left and right side, {@link #OPEN} when they say nothing. */
    private void sides(LayoutParams lp, int width) {
        lp.left = OPEN;
        lp.right = OPEN;
        View anchor = anchor(lp.either(LEFT_OF, START_OF));
        if (anchor != null) {
            lp.right = paramsOf(anchor).left - paramsOf(anchor).leftMargin - lp.rightMargin;
        }
        anchor = anchor(lp.either(RIGHT_OF, END_OF));
        if (anchor != null) {
            lp.left = paramsOf(anchor).right + paramsOf(anchor).rightMargin + lp.leftMargin;
        }
        anchor = anchor(lp.either(ALIGN_LEFT, ALIGN_START));
        if (anchor != null) {
            lp.left = paramsOf(anchor).left + lp.leftMargin;
        }
        anchor = anchor(lp.either(ALIGN_RIGHT, ALIGN_END));
        if (anchor != null) {
            lp.right = paramsOf(anchor).right - lp.rightMargin;
        }
        if (lp.either(ALIGN_PARENT_LEFT, ALIGN_PARENT_START) != 0) {
            lp.left = mPaddingLeft + lp.leftMargin;
        }
        if (lp.either(ALIGN_PARENT_RIGHT, ALIGN_PARENT_END) != 0 && width >= 0) {
            lp.right = width - mPaddingRight - lp.rightMargin;
        }
    }

    /** The same from top to bottom. */
    private void ends(View child, LayoutParams lp, int height) {
        lp.top = OPEN;
        lp.bottom = OPEN;
        View line = anchor(lp.rules[ALIGN_BASELINE]);
        if (line != null && line.getBaseline() >= 0) {
            lp.top = paramsOf(line).top + line.getBaseline() - Math.max(0, child.getBaseline());
            return;
        }
        View anchor = anchor(lp.rules[ABOVE]);
        if (anchor != null) {
            lp.bottom = paramsOf(anchor).top - paramsOf(anchor).topMargin - lp.bottomMargin;
        }
        anchor = anchor(lp.rules[BELOW]);
        if (anchor != null) {
            lp.top = paramsOf(anchor).bottom + paramsOf(anchor).bottomMargin + lp.topMargin;
        }
        anchor = anchor(lp.rules[ALIGN_TOP]);
        if (anchor != null) {
            lp.top = paramsOf(anchor).top + lp.topMargin;
        }
        anchor = anchor(lp.rules[ALIGN_BOTTOM]);
        if (anchor != null) {
            lp.bottom = paramsOf(anchor).bottom - lp.bottomMargin;
        }
        if (lp.rules[ALIGN_PARENT_TOP] != 0) {
            lp.top = mPaddingTop + lp.topMargin;
        }
        if (lp.rules[ALIGN_PARENT_BOTTOM] != 0 && height >= 0) {
            lp.bottom = height - mPaddingBottom - lp.bottomMargin;
        }
    }

    /** How large a child may be along one direction, given the ends its rules fix. */
    private static int spec(int start, int end, int wanted, int startMargin, int endMargin, int startPadding,
            int endPadding, int size) {
        if (start != OPEN && end != OPEN) {
            return MeasureSpec.makeMeasureSpec(Math.max(0, end - start), MeasureSpec.EXACTLY);
        }
        if (size < 0) {
            return wanted >= 0 ? MeasureSpec.makeMeasureSpec(wanted, MeasureSpec.EXACTLY)
                : MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED);
        }
        int from = start != OPEN ? start : startPadding + startMargin;
        int to = end != OPEN ? end : size - endPadding - endMargin;
        int room = Math.max(0, to - from);
        if (wanted >= 0) {
            return MeasureSpec.makeMeasureSpec(Math.min(room, wanted), MeasureSpec.EXACTLY);
        }
        return MeasureSpec.makeMeasureSpec(room,
            wanted == LayoutParams.MATCH_PARENT ? MeasureSpec.EXACTLY : MeasureSpec.AT_MOST);
    }

    private void closeSides(LayoutParams lp, int measured, int width, boolean wraps) {
        if (lp.left == OPEN && lp.right != OPEN) {
            lp.left = lp.right - measured;
        } else if (lp.left != OPEN && lp.right == OPEN) {
            lp.right = lp.left + measured;
        } else if (lp.left == OPEN) {
            boolean centred = lp.rules[CENTER_IN_PARENT] != 0 || lp.rules[CENTER_HORIZONTAL] != 0;
            lp.left = centred && !wraps ? mPaddingLeft + (width - mPaddingLeft - mPaddingRight - measured) / 2
                : mPaddingLeft + lp.leftMargin;
            lp.right = lp.left + measured;
        }
    }

    private void closeEnds(LayoutParams lp, int measured, int height, boolean wraps) {
        if (lp.top == OPEN && lp.bottom != OPEN) {
            lp.top = lp.bottom - measured;
        } else if (lp.top != OPEN && lp.bottom == OPEN) {
            lp.bottom = lp.top + measured;
        } else if (lp.top == OPEN) {
            boolean centred = lp.rules[CENTER_IN_PARENT] != 0 || lp.rules[CENTER_VERTICAL] != 0;
            lp.top = centred && !wraps ? mPaddingTop + (height - mPaddingTop - mPaddingBottom - measured) / 2
                : mPaddingTop + lp.topMargin;
            lp.bottom = lp.top + measured;
        }
    }

    /** Centres and right-aligns the children once this layout, sized by them, knows its own size. */
    private void settle(int width, int height, boolean wrapWidth, boolean wrapHeight) {
        for (View child : children) {
            LayoutParams lp = paramsOf(child);
            if (child.getVisibility() == GONE) {
                continue;
            }
            int w = child.getMeasuredWidth();
            int h = child.getMeasuredHeight();
            if (wrapWidth && (lp.rules[CENTER_IN_PARENT] != 0 || lp.rules[CENTER_HORIZONTAL] != 0)) {
                lp.left = mPaddingLeft + (width - mPaddingLeft - mPaddingRight - w) / 2;
                lp.right = lp.left + w;
            } else if (wrapWidth && lp.either(ALIGN_PARENT_RIGHT, ALIGN_PARENT_END) != 0) {
                lp.right = width - mPaddingRight - lp.rightMargin;
                lp.left = lp.right - w;
            }
            if (wrapHeight && (lp.rules[CENTER_IN_PARENT] != 0 || lp.rules[CENTER_VERTICAL] != 0)) {
                lp.top = mPaddingTop + (height - mPaddingTop - mPaddingBottom - h) / 2;
                lp.bottom = lp.top + h;
            } else if (wrapHeight && lp.rules[ALIGN_PARENT_BOTTOM] != 0) {
                lp.bottom = height - mPaddingBottom - lp.bottomMargin;
                lp.top = lp.bottom - h;
            }
        }
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        for (View child : children) {
            if (child.getVisibility() != GONE) {
                LayoutParams lp = paramsOf(child);
                child.layout(lp.left, lp.top, lp.right, lp.bottom);
            }
        }
    }
}
