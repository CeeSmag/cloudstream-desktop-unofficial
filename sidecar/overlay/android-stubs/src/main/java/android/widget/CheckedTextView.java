package android.widget;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;

/** A text with a mark at its end: the rows of lists one chooses from. */
@android.annotation.Implemented
public class CheckedTextView extends TextView implements Checkable {
    private static final int[] CHECKED = {android.R.attr.state_checked};
    private boolean checked = false;
    private Drawable mark;

    public CheckedTextView(Context context) {
        this(context, null);
    }

    public CheckedTextView(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    @Override public boolean isChecked() { return checked; }

    @Override
    public void setChecked(boolean checked) {
        if (this.checked != checked) {
            this.checked = checked;
            refreshDrawableState();
        }
    }

    @Override public void toggle() { setChecked(!checked); }
    public Drawable getCheckMarkDrawable() { return mark; }

    public void setCheckMarkDrawable(Drawable d) {
        mark = d;
        if (d != null) {
            d.setState(getDrawableState());
        }
        requestLayout();
    }

    private int markSize() { return mark == null ? 0 : Math.max(mark.getIntrinsicWidth(), Math.round(24 * getResources().getDisplayMetrics().density)); }
    @Override public int getCompoundPaddingRight() { return super.getCompoundPaddingRight() + markSize(); }

    @Override
    protected int[] onCreateDrawableState(int extraSpace) {
        int[] state = super.onCreateDrawableState(extraSpace + 1);
        return checked ? mergeDrawableStates(state, CHECKED) : state;
    }

    @Override
    protected void drawableStateChanged() {
        super.drawableStateChanged();
        if (mark != null) {
            mark.setState(getDrawableState());
        }
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        if (mark != null) {
            int right = getWidth() - mPaddingRight;
            int top = (getHeight() - markSize()) / 2;
            mark.setBounds(right - markSize(), top, right, top + markSize());
            mark.draw(canvas);
        }
    }
}
