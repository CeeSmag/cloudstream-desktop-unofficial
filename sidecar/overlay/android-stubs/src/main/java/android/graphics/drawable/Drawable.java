package android.graphics.drawable;

import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Path;
import android.graphics.PorterDuff;
import android.graphics.PorterDuffColorFilter;
import android.graphics.Rect;
import java.util.Arrays;

/**
 * Overlay of the pinned {@code Drawable} stub: something that can be drawn in a box, with Android's
 * contract (bounds, state, level, tint, intrinsic size, padding). Not abstract, unlike Android's, so
 * code that links to the pinned stub's constructor keeps working.
 */
@android.annotation.Implemented
public class Drawable {
    private static final int[] NO_STATE = new int[0];

    /** Told when the drawable must be drawn again; on Android a view. */
    public interface Callback {
        void invalidateDrawable(Drawable who);

        default void scheduleDrawable(Drawable who, Runnable what, long when) {}

        default void unscheduleDrawable(Drawable who, Runnable what) {}
    }

    /** What a drawable is made of, to make another one like it. */
    public abstract static class ConstantState {
        public abstract Drawable newDrawable();
    }

    private final Rect bounds = new Rect();
    private int[] state = NO_STATE;
    private int level = 0;
    private boolean visible = true;
    private Callback callback;
    private int alpha = 255;
    private ColorFilter colorFilter;
    private ColorStateList tint;
    private PorterDuff.Mode tintMode = PorterDuff.Mode.SRC_IN;

    public Drawable() {}

    public void draw(Canvas canvas) {}

    public void setBounds(int left, int top, int right, int bottom) {
        if (bounds.left != left || bounds.top != top || bounds.right != right || bounds.bottom != bottom) {
            bounds.set(left, top, right, bottom);
            onBoundsChange(bounds);
        }
    }

    public void setBounds(Rect rect) { setBounds(rect.left, rect.top, rect.right, rect.bottom); }
    public final Rect getBounds() { return bounds; }
    public final Rect copyBounds() { return new Rect(bounds); }
    protected void onBoundsChange(Rect bounds) {}

    /** The natural size in pixels, or -1 when it has none (a colour, a shape without a size). */
    public int getIntrinsicWidth() { return -1; }
    public int getIntrinsicHeight() { return -1; }
    public int getMinimumWidth() { return Math.max(0, getIntrinsicWidth()); }
    public int getMinimumHeight() { return Math.max(0, getIntrinsicHeight()); }

    /** Fills {@code padding} with the room a view must leave inside. {@code false} when there is none. */
    public boolean getPadding(Rect padding) {
        padding.set(0, 0, 0, 0);
        return false;
    }

    public final void setCallback(Callback callback) { this.callback = callback; }
    public Callback getCallback() { return callback; }

    public void invalidateSelf() {
        if (callback != null) {
            callback.invalidateDrawable(this);
        }
    }

    public boolean isStateful() { return tint != null && tint.isStateful(); }
    public int[] getState() { return state; }

    public boolean setState(int[] stateSet) {
        int[] next = stateSet != null ? stateSet : NO_STATE;
        if (Arrays.equals(state, next)) {
            return false;
        }
        state = next.clone();
        return onStateChange(state) || isStateful();
    }

    protected boolean onStateChange(int[] state) { return false; }
    public final int getLevel() { return level; }

    public final boolean setLevel(int level) {
        if (this.level == level) {
            return false;
        }
        this.level = level;
        return onLevelChange(level);
    }

    protected boolean onLevelChange(int level) { return false; }
    public final boolean isVisible() { return visible; }

    public boolean setVisible(boolean visible, boolean restart) {
        boolean changed = this.visible != visible;
        this.visible = visible;
        return changed;
    }

    public void setAlpha(int alpha) {
        this.alpha = Math.max(0, Math.min(255, alpha));
        invalidateSelf();
    }

    public int getAlpha() { return alpha; }

    public void setColorFilter(ColorFilter filter) {
        colorFilter = filter;
        invalidateSelf();
    }

    public void setColorFilter(int color, PorterDuff.Mode mode) {
        setColorFilter(new PorterDuffColorFilter(color, mode));
    }

    public void clearColorFilter() { setColorFilter(null); }
    public ColorFilter getColorFilter() { return colorFilter; }
    public final void setTint(int color) { setTintList(ColorStateList.valueOf(color)); }

    public void setTintList(ColorStateList tint) {
        this.tint = tint;
        invalidateSelf();
    }

    public void setTintMode(PorterDuff.Mode mode) {
        tintMode = mode != null ? mode : PorterDuff.Mode.SRC_IN;
        invalidateSelf();
    }

    /** What to colour the drawing with: the filter the plugin set, else its tint, else nothing. */
    protected ColorFilter effectiveFilter() {
        if (colorFilter != null) {
            return colorFilter;
        }
        return tint == null ? null
            : new PorterDuffColorFilter(tint.getColorForState(state, tint.getDefaultColor()), tintMode);
    }

    public int getOpacity() { return -3; }
    public Drawable mutate() { return this; }
    public ConstantState getConstantState() { return null; }
    public Drawable getCurrent() { return this; }
    public void jumpToCurrentState() {}

    /** The outline a view with this background is cut to and casts its shadow from; {@code null}: a box. */
    public Path getDesktopOutline() { return null; }
}
