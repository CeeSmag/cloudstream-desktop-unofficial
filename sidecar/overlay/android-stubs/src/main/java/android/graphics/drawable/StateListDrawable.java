package android.graphics.drawable;

import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Path;
import android.graphics.Rect;
import android.util.StateSet;
import java.util.ArrayList;
import java.util.List;

/** Overlay of the pinned {@code StateListDrawable}: Android's {@code <selector>}, first match wins. */
@android.annotation.Implemented
public class StateListDrawable extends Drawable {
    private final List<int[]> sets = new ArrayList<>();
    private final List<Drawable> drawables = new ArrayList<>();

    public StateListDrawable() {}

    public void addState(int[] stateSet, Drawable drawable) {
        if (drawable != null) {
            sets.add(stateSet != null ? stateSet.clone() : new int[0]);
            drawables.add(drawable);
        }
    }

    public int getStateCount() { return drawables.size(); }

    public Drawable getStateDrawable(int index) {
        return index < 0 || index >= drawables.size() ? null : drawables.get(index);
    }

    public void setEnterFadeDuration(int ms) {}
    public void setExitFadeDuration(int ms) {}

    @Override
    public Drawable getCurrent() {
        for (int i = 0; i < sets.size(); i++) {
            if (StateSet.stateSetMatches(sets.get(i), getState())) {
                return drawables.get(i);
            }
        }
        return null;
    }

    @Override public boolean isStateful() { return true; }

    @Override
    protected boolean onStateChange(int[] state) {
        for (Drawable drawable : drawables) {
            drawable.setState(state);
        }
        return true;
    }

    @Override
    protected boolean onLevelChange(int level) {
        for (Drawable drawable : drawables) {
            drawable.setLevel(level);
        }
        return true;
    }

    @Override
    public void draw(Canvas canvas) {
        Drawable current = getCurrent();
        if (current == null) {
            return;
        }
        ColorFilter filter = effectiveFilter();
        if (filter != null) {
            current.setColorFilter(filter);
        }
        current.setBounds(getBounds());
        current.draw(canvas);
    }

    @Override
    public int getIntrinsicWidth() {
        Drawable current = getCurrent();
        return current != null ? current.getIntrinsicWidth() : -1;
    }

    @Override
    public int getIntrinsicHeight() {
        Drawable current = getCurrent();
        return current != null ? current.getIntrinsicHeight() : -1;
    }

    @Override
    public boolean getPadding(Rect padding) {
        Drawable current = getCurrent();
        return current != null ? current.getPadding(padding) : super.getPadding(padding);
    }

    @Override
    public Path getDesktopOutline() {
        Drawable current = getCurrent();
        if (current == null) {
            return null;
        }
        current.setBounds(getBounds());
        return current.getDesktopOutline();
    }
}
