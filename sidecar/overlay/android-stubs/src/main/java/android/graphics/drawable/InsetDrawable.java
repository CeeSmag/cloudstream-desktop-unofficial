package android.graphics.drawable;

import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Path;
import android.graphics.Rect;

/** A drawable with room around it. */
@android.annotation.Implemented
public class InsetDrawable extends Drawable {
    private final Drawable drawable;
    private final Rect insets;

    public InsetDrawable(Drawable drawable, int inset) {
        this(drawable, inset, inset, inset, inset);
    }

    public InsetDrawable(Drawable drawable, int left, int top, int right, int bottom) {
        this.drawable = drawable;
        this.insets = new Rect(left, top, right, bottom);
    }

    public Drawable getDrawable() { return drawable; }

    @Override
    protected void onBoundsChange(Rect bounds) {
        if (drawable != null) {
            drawable.setBounds(bounds.left + insets.left, bounds.top + insets.top, bounds.right - insets.right,
                bounds.bottom - insets.bottom);
        }
    }

    @Override
    public void draw(Canvas canvas) {
        if (drawable == null) {
            return;
        }
        ColorFilter filter = effectiveFilter();
        if (filter != null) {
            drawable.setColorFilter(filter);
        }
        drawable.draw(canvas);
    }

    @Override
    public void setAlpha(int alpha) {
        super.setAlpha(alpha);
        if (drawable != null) {
            drawable.setAlpha(alpha);
        }
    }

    @Override
    public int getIntrinsicWidth() {
        int own = drawable != null ? drawable.getIntrinsicWidth() : -1;
        return own < 0 ? -1 : own + insets.left + insets.right;
    }

    @Override
    public int getIntrinsicHeight() {
        int own = drawable != null ? drawable.getIntrinsicHeight() : -1;
        return own < 0 ? -1 : own + insets.top + insets.bottom;
    }

    @Override
    public boolean getPadding(Rect padding) {
        boolean own = drawable != null && drawable.getPadding(padding);
        if (!own) {
            padding.setEmpty();
        }
        padding.set(padding.left + insets.left, padding.top + insets.top, padding.right + insets.right,
            padding.bottom + insets.bottom);
        return own || insets.left + insets.top + insets.right + insets.bottom != 0;
    }

    @Override public boolean isStateful() { return super.isStateful() || drawable != null && drawable.isStateful(); }
    @Override protected boolean onStateChange(int[] state) { return drawable != null && drawable.setState(state); }
    @Override protected boolean onLevelChange(int level) { return drawable != null && drawable.setLevel(level); }
    @Override public Path getDesktopOutline() { return drawable != null ? drawable.getDesktopOutline() : null; }
}
