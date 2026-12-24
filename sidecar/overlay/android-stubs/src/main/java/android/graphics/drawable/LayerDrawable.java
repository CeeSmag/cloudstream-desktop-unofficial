package android.graphics.drawable;

import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Path;
import android.graphics.Rect;
import android.view.Gravity;

/** Overlay of the pinned {@code LayerDrawable}: several drawables on top of each other. */
@android.annotation.Implemented
public class LayerDrawable extends Drawable {
    private final Drawable[] layers;
    private final int[] ids;
    private final Rect[] insets;
    private final int[] gravities;
    private final int[][] sizes;

    public LayerDrawable(Drawable[] layers) {
        this.layers = layers != null ? layers.clone() : new Drawable[0];
        int count = this.layers.length;
        ids = new int[count];
        insets = new Rect[count];
        gravities = new int[count];
        sizes = new int[count][];
        for (int i = 0; i < count; i++) {
            insets[i] = new Rect();
            sizes[i] = new int[] {-1, -1};
        }
    }

    public int getNumberOfLayers() { return layers.length; }

    public Drawable getDrawable(int index) {
        return index < 0 || index >= layers.length ? null : layers[index];
    }

    public void setId(int index, int id) { ids[index] = id; }
    public int getId(int index) { return ids[index]; }

    public Drawable findDrawableByLayerId(int id) {
        for (int i = 0; i < layers.length; i++) {
            if (ids[i] == id) {
                return layers[i];
            }
        }
        return null;
    }

    public void setLayerInset(int index, int l, int t, int r, int b) { insets[index].set(l, t, r, b); }
    public void setLayerGravity(int index, int gravity) { gravities[index] = gravity; }
    public void setLayerSize(int index, int width, int height) { sizes[index] = new int[] {width, height}; }

    private void place(int index, Rect bounds) {
        Rect room = new Rect(bounds);
        Rect in = insets[index];
        room.set(room.left + in.left, room.top + in.top, room.right - in.right, room.bottom - in.bottom);
        int w = sizes[index][0];
        int h = sizes[index][1];
        int gravity = gravities[index];
        if (gravity == 0 && w < 0 && h < 0) {
            layers[index].setBounds(room);
            return;
        }
        // A size without a gravity, or a gravity without a size, uses the drawable's own size.
        int width = w >= 0 ? w : gravity == 0 ? room.width() : natural(layers[index].getIntrinsicWidth(), room.width());
        int height = h >= 0 ? h : gravity == 0 ? room.height() : natural(layers[index].getIntrinsicHeight(), room.height());
        Rect placed = new Rect();
        Gravity.apply(gravity == 0 ? Gravity.START | Gravity.TOP : gravity, width, height, room, placed);
        layers[index].setBounds(placed);
    }

    private static int natural(int size, int room) { return size >= 0 ? size : room; }

    @Override
    protected void onBoundsChange(Rect bounds) {
        for (int i = 0; i < layers.length; i++) {
            if (layers[i] != null) {
                place(i, bounds);
            }
        }
    }

    @Override
    public void draw(Canvas canvas) {
        onBoundsChange(getBounds());
        ColorFilter filter = effectiveFilter();
        for (Drawable layer : layers) {
            if (layer == null) {
                continue;
            }
            if (filter != null) {
                layer.setColorFilter(filter);
            }
            layer.draw(canvas);
        }
    }

    @Override
    public void setAlpha(int alpha) {
        for (Drawable layer : layers) {
            if (layer != null) {
                layer.setAlpha(alpha);
            }
        }
        super.setAlpha(alpha);
    }

    @Override
    public int getIntrinsicWidth() {
        int widest = -1;
        for (int i = 0; i < layers.length; i++) {
            int own = sizes[i][0] >= 0 ? sizes[i][0] : layers[i] != null ? layers[i].getIntrinsicWidth() : -1;
            widest = own < 0 ? widest : Math.max(widest, own + insets[i].left + insets[i].right);
        }
        return widest;
    }

    @Override
    public int getIntrinsicHeight() {
        int tallest = -1;
        for (int i = 0; i < layers.length; i++) {
            int own = sizes[i][1] >= 0 ? sizes[i][1] : layers[i] != null ? layers[i].getIntrinsicHeight() : -1;
            tallest = own < 0 ? tallest : Math.max(tallest, own + insets[i].top + insets[i].bottom);
        }
        return tallest;
    }

    @Override
    public boolean getPadding(Rect padding) {
        padding.setEmpty();
        Rect one = new Rect();
        for (Drawable layer : layers) {
            if (layer != null && layer.getPadding(one)) {
                padding.set(padding.left + one.left, padding.top + one.top, padding.right + one.right,
                    padding.bottom + one.bottom);
            }
        }
        return padding.left + padding.top + padding.right + padding.bottom > 0;
    }

    @Override
    public boolean isStateful() {
        for (Drawable layer : layers) {
            if (layer != null && layer.isStateful()) {
                return true;
            }
        }
        return super.isStateful();
    }

    @Override
    protected boolean onStateChange(int[] state) {
        boolean changed = false;
        for (Drawable layer : layers) {
            changed |= layer != null && layer.setState(state);
        }
        return changed;
    }

    @Override
    protected boolean onLevelChange(int level) {
        boolean changed = false;
        for (Drawable layer : layers) {
            changed |= layer != null && layer.setLevel(level);
        }
        return changed;
    }

    @Override
    public Path getDesktopOutline() {
        for (Drawable layer : layers) {
            Path outline = layer != null ? layer.getDesktopOutline() : null;
            if (outline != null) {
                return outline;
            }
        }
        return null;
    }
}
