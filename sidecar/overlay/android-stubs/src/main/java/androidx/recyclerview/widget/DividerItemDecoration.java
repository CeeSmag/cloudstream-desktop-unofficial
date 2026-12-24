package androidx.recyclerview.widget;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.view.View;

/** A line between the items; the app's theme makes it see-through unless the plugin sets its own. */
@android.annotation.Implemented
public class DividerItemDecoration extends RecyclerView.ItemDecoration {
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;

    private Drawable divider;
    private int orientation;

    public DividerItemDecoration(Context context, int orientation) {
        this.orientation = orientation;
    }

    public void setOrientation(int orientation) { this.orientation = orientation; }
    public void setDrawable(Drawable drawable) { divider = drawable; }
    public Drawable getDrawable() { return divider; }

    @Override
    public void getItemOffsets(Rect outRect, View view, RecyclerView parent, RecyclerView.State state) {
        if (divider == null) {
            outRect.set(0, 0, 0, 0);
        } else if (orientation == VERTICAL) {
            outRect.set(0, 0, 0, Math.max(0, divider.getIntrinsicHeight()));
        } else {
            outRect.set(0, 0, Math.max(0, divider.getIntrinsicWidth()), 0);
        }
    }

    @Override
    public void onDraw(Canvas c, RecyclerView parent, RecyclerView.State state) {
        if (divider == null) {
            return;
        }
        for (int i = 0; i < parent.getChildCount(); i++) {
            View child = parent.getChildAt(i);
            if (orientation == VERTICAL) {
                divider.setBounds(parent.getPaddingLeft(), child.getBottom(),
                    parent.getWidth() - parent.getPaddingRight(), child.getBottom() + divider.getIntrinsicHeight());
            } else {
                divider.setBounds(child.getRight(), parent.getPaddingTop(),
                    child.getRight() + divider.getIntrinsicWidth(), parent.getHeight() - parent.getPaddingBottom());
            }
            divider.draw(c);
        }
    }
}
