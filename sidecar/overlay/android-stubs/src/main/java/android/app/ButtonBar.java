package android.app;

import android.content.Context;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.Space;

/**
 * The buttons of an alert dialog in one row, or below each other when they do not fit: AppCompat's
 * {@code ButtonBarLayout}.
 */
final class ButtonBar extends LinearLayout {
    private View neutral;
    private View negative;
    private View positive;
    private View gap;

    ButtonBar(Context context) {
        super(context);
    }

    void fill(View neutral, View negative, View positive) {
        this.neutral = neutral;
        this.negative = negative;
        this.positive = positive;
        gap = new Space(getContext());
        gap.setLayoutParams(new LayoutParams(0, 0, 1f));
        order(false);
    }

    private void order(boolean stacked) {
        removeAllViews();
        setOrientation(stacked ? VERTICAL : HORIZONTAL);
        setGravity(stacked ? Gravity.END : Gravity.BOTTOM);
        View[] order = stacked ? new View[] {positive, negative, neutral} : new View[] {neutral, gap, negative, positive};
        for (View view : order) {
            addView(view);
        }
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int open = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED);
        int wanted = getPaddingLeft() + getPaddingRight();
        for (View view : new View[] {neutral, negative, positive}) {
            if (view.getVisibility() != GONE) {
                view.measure(open, open);
                ViewGroup.MarginLayoutParams lp = (ViewGroup.MarginLayoutParams) view.getLayoutParams();
                wanted += view.getMeasuredWidth() + lp.leftMargin + lp.rightMargin;
            }
        }
        boolean stacked = MeasureSpec.getMode(widthMeasureSpec) != MeasureSpec.UNSPECIFIED
            && wanted > MeasureSpec.getSize(widthMeasureSpec);
        if (stacked != (getOrientation() == VERTICAL)) {
            order(stacked);
        }
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
    }
}
