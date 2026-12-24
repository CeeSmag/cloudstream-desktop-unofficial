package android.widget;

import android.content.Context;
import android.content.res.DesktopAttributes;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;

/**
 * Overlay of the pinned {@code LinearLayout} stub: views in a row or a column, with weights, by the
 * rules of AOSP's {@code LinearLayout} (Apache License 2.0). Both directions share one set of rules:
 * "along" is the direction the views follow each other in, "across" the other one.
 */
@android.annotation.Implemented
public class LinearLayout extends ViewGroup {
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;
    public static final int SHOW_DIVIDER_NONE = 0;
    public static final int SHOW_DIVIDER_BEGINNING = 1;
    public static final int SHOW_DIVIDER_MIDDLE = 2;
    public static final int SHOW_DIVIDER_END = 4;

    public int orientation = HORIZONTAL;
    public int gravity = Gravity.START | Gravity.TOP;
    private float weightSum = -1f;
    private boolean baselineAligned = true;
    private Drawable divider;
    private int showDividers = SHOW_DIVIDER_NONE;
    /** How long all children are together, along; what is left is where gravity puts them. */
    private int totalLength = 0;

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public float weight = 0f;
        public int gravity = -1;

        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(int width, int height, float weight) {
            super(width, height);
            this.weight = weight;
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
        }

        public LayoutParams(ViewGroup.MarginLayoutParams source) {
            super(source);
        }

        public LayoutParams(LayoutParams source) {
            super(source);
            weight = source.weight;
            gravity = source.gravity;
        }

        public LayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
            DesktopAttributes values = DesktopAttributes.Companion.of(attrs, c);
            if (values != null) {
                Float share = values.decimal("layout_weight");
                weight = share != null ? share : 0f;
                Integer place = values.number("layout_gravity");
                gravity = place != null ? place : -1;
            }
        }
    }

    public LinearLayout() {}

    public LinearLayout(Context context) {
        super(context);
    }

    public LinearLayout(Context context, Object attrs) {
        this(context, attrs instanceof AttributeSet ? (AttributeSet) attrs : null);
    }

    public LinearLayout(Context context, AttributeSet attrs) {
        super(context, attrs);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values == null) {
            return;
        }
        Integer direction = values.number("orientation");
        orientation = direction != null ? direction : HORIZONTAL;
        Integer place = values.number("gravity");
        if (place != null) {
            setGravity(place);
        }
        Float sum = values.decimal("weightSum");
        weightSum = sum != null ? sum : -1f;
        Boolean aligned = values.flag("baselineAligned");
        baselineAligned = aligned == null || aligned;
        divider = values.drawable("divider");
        Integer shown = values.number("showDividers");
        showDividers = shown != null ? shown : SHOW_DIVIDER_NONE;
    }

    public LinearLayout(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public LinearLayout(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this(context, attrs);
    }

    public void setOrientation(int orientation) {
        if (this.orientation != orientation) {
            this.orientation = orientation;
            requestLayout();
        }
    }

    public int getOrientation() { return orientation; }

    /** A gravity for one direction leaves the other at the start, as on Android. */
    public void setGravity(int gravity) {
        int full = gravity;
        if ((full & Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK) == 0) {
            full |= Gravity.START;
        }
        if ((full & Gravity.VERTICAL_GRAVITY_MASK) == 0) {
            full |= Gravity.TOP;
        }
        if (this.gravity != full) {
            this.gravity = full;
            requestLayout();
        }
    }

    public int getGravity() { return gravity; }

    public void setHorizontalGravity(int horizontalGravity) {
        setGravity(gravity & ~Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK
            | horizontalGravity & Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK);
    }

    public void setVerticalGravity(int verticalGravity) {
        setGravity(gravity & ~Gravity.VERTICAL_GRAVITY_MASK | verticalGravity & Gravity.VERTICAL_GRAVITY_MASK);
    }

    public float getWeightSum() { return weightSum; }

    public void setWeightSum(float weightSum) {
        this.weightSum = Math.max(0f, weightSum);
        requestLayout();
    }

    public void setBaselineAligned(boolean baselineAligned) {
        this.baselineAligned = baselineAligned;
        requestLayout();
    }

    public void setMeasureWithLargestChildEnabled(boolean enabled) {}
    public Drawable getDividerDrawable() { return divider; }

    public void setDividerDrawable(Drawable divider) {
        this.divider = divider;
        requestLayout();
    }

    public void setShowDividers(int showDividers) {
        this.showDividers = showDividers;
        requestLayout();
    }

    public void setDividerPadding(int padding) {}

    @Override
    protected LayoutParams generateDefaultLayoutParams() {
        return new LayoutParams(orientation == HORIZONTAL ? LayoutParams.WRAP_CONTENT : LayoutParams.MATCH_PARENT,
            LayoutParams.WRAP_CONTENT);
    }

    @Override public LayoutParams generateLayoutParams(AttributeSet attrs) { return new LayoutParams(getContext(), attrs); }
    @Override protected ViewGroup.LayoutParams generateLayoutParams(ViewGroup.LayoutParams p) { return new LayoutParams(p); }
    @Override protected boolean checkLayoutParams(ViewGroup.LayoutParams p) { return p instanceof LayoutParams; }

    // ---- both directions, one set of rules ----

    private boolean isVertical() { return orientation == VERTICAL; }
    private static LayoutParams paramsOf(View child) { return (LayoutParams) child.getLayoutParams(); }
    private int lengthOf(View child) { return isVertical() ? child.getMeasuredHeight() : child.getMeasuredWidth(); }
    private int breadthOf(View child) { return isVertical() ? child.getMeasuredWidth() : child.getMeasuredHeight(); }
    private int wantedLength(LayoutParams lp) { return isVertical() ? lp.height : lp.width; }
    private int wantedBreadth(LayoutParams lp) { return isVertical() ? lp.width : lp.height; }

    private int marginsAlong(LayoutParams lp) {
        return isVertical() ? lp.topMargin + lp.bottomMargin : lp.leftMargin + lp.rightMargin;
    }

    private int marginsAcross(LayoutParams lp) {
        return isVertical() ? lp.leftMargin + lp.rightMargin : lp.topMargin + lp.bottomMargin;
    }

    private int paddingAlong() { return isVertical() ? mPaddingTop + mPaddingBottom : mPaddingLeft + mPaddingRight; }
    private int paddingAcross() { return isVertical() ? mPaddingLeft + mPaddingRight : mPaddingTop + mPaddingBottom; }

    private int dividerLength() {
        if (divider == null || showDividers == SHOW_DIVIDER_NONE) {
            return 0;
        }
        return Math.max(0, isVertical() ? divider.getIntrinsicHeight() : divider.getIntrinsicWidth());
    }

    /** Whether a divider comes before the {@code index}th child; its number of children asks for the last one. */
    private boolean hasDividerBefore(int index) {
        if (dividerLength() == 0) {
            return false;
        }
        if (index == getChildCount()) {
            return (showDividers & SHOW_DIVIDER_END) != 0;
        }
        for (int i = index - 1; i >= 0; i--) {
            if (getChildAt(i).getVisibility() != GONE) {
                return (showDividers & SHOW_DIVIDER_MIDDLE) != 0;
            }
        }
        return (showDividers & SHOW_DIVIDER_BEGINNING) != 0;
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        if (isVertical()) {
            new Pass(heightMeasureSpec, widthMeasureSpec).run();
        } else {
            new Pass(widthMeasureSpec, heightMeasureSpec).run();
        }
    }

    /** One round of measuring: first everyone as they are, then the room left over by weight. */
    private final class Pass {
        final int alongSpec;
        final int acrossSpec;
        final int alongMode;
        final int acrossMode;
        float totalWeight = 0f;
        /** The widest child, across, margins included. */
        int breadth = 0;
        /** The widest child that did not ask to fill, and the widest with a weight. */
        int fixedBreadth = 0;
        int weightedBreadth = 0;
        boolean allFill = true;
        boolean someFill = false;
        int consumedBySized = 0;
        /** How far texts in a row reach above and below their shared baseline. */
        int above = -1;
        int below = -1;
        int state = 0;

        Pass(int alongSpec, int acrossSpec) {
            this.alongSpec = alongSpec;
            this.acrossSpec = acrossSpec;
            alongMode = MeasureSpec.getMode(alongSpec);
            acrossMode = MeasureSpec.getMode(acrossSpec);
        }

        void run() {
            totalLength = 0;
            boolean skipped = measureAll();
            if (hasDividerBefore(getChildCount())) {
                totalLength += dividerLength();
            }
            totalLength += paddingAlong();
            int wanted = Math.max(totalLength,
                isVertical() ? getSuggestedMinimumHeight() : getSuggestedMinimumWidth());
            int lengthAndState = resolveSizeAndState(wanted, alongSpec, 0);
            int length = lengthAndState & MEASURED_SIZE_MASK;
            // Room left over (or missing) that the children with a weight share.
            int spare = length - totalLength + consumedBySized;
            if (skipped || spare != 0 && totalWeight > 0f) {
                shareOut(spare, length);
            } else {
                fixedBreadth = Math.max(fixedBreadth, weightedBreadth);
            }
            if (above >= 0) {
                breadth = Math.max(breadth, above + below);
            }
            if (!allFill && acrossMode != MeasureSpec.EXACTLY) {
                breadth = fixedBreadth;
            }
            breadth += paddingAcross();
            breadth = Math.max(breadth, isVertical() ? getSuggestedMinimumWidth() : getSuggestedMinimumHeight());
            int across = resolveSizeAndState(breadth, acrossSpec, isVertical() ? state : state << 16);
            setMeasuredDimension(isVertical() ? across : lengthAndState, isVertical() ? lengthAndState : across);
            if (someFill) {
                fillAcross();
            }
        }

        private void measure(View child, LayoutParams lp, int lengthSpec) {
            int breadthSpec = getChildMeasureSpec(acrossSpec, paddingAcross() + marginsAcross(lp), wantedBreadth(lp));
            child.measure(isVertical() ? breadthSpec : lengthSpec, isVertical() ? lengthSpec : breadthSpec);
        }

        private boolean measureAll() {
            boolean skipped = false;
            for (int i = 0; i < getChildCount(); i++) {
                View child = getChildAt(i);
                if (child.getVisibility() == GONE) {
                    continue;
                }
                if (hasDividerBefore(i)) {
                    totalLength += dividerLength();
                }
                LayoutParams lp = paramsOf(child);
                totalWeight += lp.weight;
                boolean onlySpare = wantedLength(lp) == 0 && lp.weight > 0f;
                if (alongMode == MeasureSpec.EXACTLY && onlySpare) {
                    // It gets its size from what is left over; no need to measure it now.
                    totalLength = Math.max(totalLength, totalLength + marginsAlong(lp));
                    skipped = true;
                } else {
                    measureOne(child, lp, onlySpare);
                }
                noteBreadth(child, lp);
            }
            return skipped;
        }

        private void measureOne(View child, LayoutParams lp, boolean onlySpare) {
            int used = totalWeight == 0f ? totalLength : 0;
            int wanted = onlySpare ? LayoutParams.WRAP_CONTENT : wantedLength(lp);
            measure(child, lp, getChildMeasureSpec(alongSpec, paddingAlong() + marginsAlong(lp) + used, wanted));
            int length = lengthOf(child);
            if (onlySpare) {
                consumedBySized += length;
            }
            totalLength = Math.max(totalLength, totalLength + length + marginsAlong(lp));
        }

        private void noteBreadth(View child, LayoutParams lp) {
            boolean fills = wantedBreadth(lp) == LayoutParams.MATCH_PARENT;
            if (acrossMode != MeasureSpec.EXACTLY && fills) {
                someFill = true;
            }
            int margin = marginsAcross(lp);
            int measured = breadthOf(child) + margin;
            state = combineMeasuredStates(state, child.getMeasuredState());
            noteBaseline(child, lp, measured);
            breadth = Math.max(breadth, measured);
            allFill &= fills;
            int counted = fills && acrossMode != MeasureSpec.EXACTLY ? margin : measured;
            if (lp.weight > 0f) {
                weightedBreadth = Math.max(weightedBreadth, counted);
            } else {
                fixedBreadth = Math.max(fixedBreadth, counted);
            }
        }

        private void noteBaseline(View child, LayoutParams lp, int measured) {
            if (isVertical() || !baselineAligned) {
                return;
            }
            int baseline = child.getBaseline();
            if (baseline >= 0) {
                above = Math.max(above, baseline + lp.topMargin);
                below = Math.max(below, measured - baseline - lp.topMargin);
            }
        }

        /** Gives every child with a weight its share, making it larger, or smaller when there is too little. */
        private void shareOut(int spareRoom, int length) {
            float weights = weightSum > 0f ? weightSum : totalWeight;
            int spare = spareRoom;
            totalLength = 0;
            above = -1;
            below = -1;
            int noted = fixedBreadth;
            breadth = 0;
            state = 0;
            allFill = true;
            for (int i = 0; i < getChildCount(); i++) {
                View child = getChildAt(i);
                if (child.getVisibility() == GONE) {
                    continue;
                }
                if (hasDividerBefore(i)) {
                    totalLength += dividerLength();
                }
                LayoutParams lp = paramsOf(child);
                if (lp.weight > 0f) {
                    int share = (int) (lp.weight * spare / weights);
                    spare -= share;
                    weights -= lp.weight;
                    boolean onlySpare = wantedLength(lp) == 0;
                    int own = onlySpare ? share : lengthOf(child) + share;
                    measure(child, lp, MeasureSpec.makeMeasureSpec(Math.max(0, own), MeasureSpec.EXACTLY));
                }
                fixedBreadth = noted;
                noteBreadth(child, lp);
                noted = Math.max(fixedBreadth, lp.weight > 0f ? weightedNow(child, lp) : 0);
                totalLength = Math.max(totalLength, totalLength + lengthOf(child) + marginsAlong(lp));
            }
            fixedBreadth = noted;
            if (hasDividerBefore(getChildCount())) {
                totalLength += dividerLength();
            }
            totalLength += paddingAlong();
        }

        private int weightedNow(View child, LayoutParams lp) {
            boolean fills = wantedBreadth(lp) == LayoutParams.MATCH_PARENT && acrossMode != MeasureSpec.EXACTLY;
            return marginsAcross(lp) + (fills ? 0 : breadthOf(child));
        }

        /** Children that fill across are as wide as the widest of the others, now that this is known. */
        private void fillAcross() {
            int size = isVertical() ? getMeasuredWidth() : getMeasuredHeight();
            for (int i = 0; i < getChildCount(); i++) {
                View child = getChildAt(i);
                LayoutParams lp = paramsOf(child);
                if (child.getVisibility() == GONE || wantedBreadth(lp) != LayoutParams.MATCH_PARENT) {
                    continue;
                }
                int across = MeasureSpec.makeMeasureSpec(
                    Math.max(0, size - paddingAcross() - marginsAcross(lp)), MeasureSpec.EXACTLY);
                int along = MeasureSpec.makeMeasureSpec(lengthOf(child), MeasureSpec.EXACTLY);
                child.measure(isVertical() ? across : along, isVertical() ? along : across);
            }
        }
    }

    private int gravityOf(LayoutParams lp) { return lp.gravity < 0 ? gravity : lp.gravity; }

    /** Texts next to each other at the top (or bottom) stand on one line; centred ones do not. */
    private boolean sharesBaseline(View child, int side) {
        LayoutParams lp = paramsOf(child);
        return baselineAligned && child.getVisibility() != GONE && lp.height != LayoutParams.MATCH_PARENT
            && (gravityOf(lp) & Gravity.VERTICAL_GRAVITY_MASK) == side && child.getBaseline() >= 0;
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        if (isVertical()) {
            layoutVertical(r - l, b - t);
        } else {
            layoutHorizontal(r - l, b - t);
        }
    }

    private void layoutVertical(int width, int height) {
        int y = startAlong(gravity & Gravity.VERTICAL_GRAVITY_MASK, Gravity.BOTTOM, Gravity.CENTER_VERTICAL,
            mPaddingTop, height);
        int room = width - mPaddingLeft - mPaddingRight;
        for (int i = 0; i < getChildCount(); i++) {
            View child = getChildAt(i);
            if (child.getVisibility() == GONE) {
                continue;
            }
            LayoutParams lp = paramsOf(child);
            int w = child.getMeasuredWidth();
            int x;
            switch (gravityOf(lp) & Gravity.HORIZONTAL_GRAVITY_MASK) {
                case Gravity.CENTER_HORIZONTAL:
                    x = mPaddingLeft + (room - w) / 2 + lp.leftMargin - lp.rightMargin;
                    break;
                case Gravity.RIGHT:
                    x = width - mPaddingRight - w - lp.rightMargin;
                    break;
                default:
                    x = mPaddingLeft + lp.leftMargin;
            }
            if (hasDividerBefore(i)) {
                y += dividerLength();
            }
            y += lp.topMargin;
            child.layout(x, y, x + w, y + child.getMeasuredHeight());
            y += child.getMeasuredHeight() + lp.bottomMargin;
        }
    }

    private int startAlong(int own, int end, int centre, int start, int size) {
        if (own == end) {
            return start + size - totalLength;
        }
        return own == centre ? start + (size - totalLength) / 2 : start;
    }

    private void layoutHorizontal(int width, int height) {
        int x = startAlong(gravity & Gravity.HORIZONTAL_GRAVITY_MASK, Gravity.RIGHT, Gravity.CENTER_HORIZONTAL,
            mPaddingLeft, width);
        int above = 0;
        int below = 0;
        for (int i = 0; i < getChildCount(); i++) {
            View child = getChildAt(i);
            if (sharesBaseline(child, Gravity.TOP)) {
                above = Math.max(above, child.getBaseline() + paramsOf(child).topMargin);
            } else if (sharesBaseline(child, Gravity.BOTTOM)) {
                below = Math.max(below, child.getMeasuredHeight() - child.getBaseline() + paramsOf(child).bottomMargin);
            }
        }
        int room = height - mPaddingTop - mPaddingBottom;
        for (int i = 0; i < getChildCount(); i++) {
            View child = getChildAt(i);
            if (child.getVisibility() == GONE) {
                continue;
            }
            LayoutParams lp = paramsOf(child);
            int h = child.getMeasuredHeight();
            int y;
            switch (gravityOf(lp) & Gravity.VERTICAL_GRAVITY_MASK) {
                case Gravity.CENTER_VERTICAL:
                    y = mPaddingTop + (room - h) / 2 + lp.topMargin - lp.bottomMargin;
                    break;
                case Gravity.BOTTOM:
                    y = height - mPaddingBottom - (sharesBaseline(child, Gravity.BOTTOM)
                        ? below + child.getBaseline() : h + lp.bottomMargin);
                    break;
                default:
                    y = mPaddingTop + (sharesBaseline(child, Gravity.TOP) ? above - child.getBaseline() : lp.topMargin);
            }
            if (hasDividerBefore(i)) {
                x += dividerLength();
            }
            x += lp.leftMargin;
            child.layout(x, y, x + child.getMeasuredWidth(), y + h);
            x += child.getMeasuredWidth() + lp.rightMargin;
        }
    }

    @Override
    protected void onDraw(Canvas canvas) {
        if (dividerLength() == 0) {
            return;
        }
        for (int i = 0; i <= getChildCount(); i++) {
            if (hasDividerBefore(i) && (i == getChildCount() || getChildAt(i).getVisibility() != GONE)) {
                drawDivider(canvas, i);
            }
        }
    }

    private void drawDivider(Canvas canvas, int index) {
        int size = dividerLength();
        View next = getChildAt(index);
        if (isVertical()) {
            int at = next != null ? next.getTop() - paramsOf(next).topMargin - size : getHeight() - mPaddingBottom - size;
            divider.setBounds(mPaddingLeft, at, getWidth() - mPaddingRight, at + size);
        } else {
            int at = next != null ? next.getLeft() - paramsOf(next).leftMargin - size : getWidth() - mPaddingRight - size;
            divider.setBounds(at, mPaddingTop, at + size, getHeight() - mPaddingBottom);
        }
        divider.draw(canvas);
    }
}
