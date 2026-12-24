package android.graphics.drawable;

import android.R;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.util.StateSet;

/**
 * Overlay of the pinned {@code RippleDrawable}: its content, with the ripple colour over it while the
 * view is pressed, focused or under the mouse. The growing circle itself is not drawn.
 */
@android.annotation.Implemented
public class RippleDrawable extends LayerDrawable {
    private final Drawable mask;
    private ColorStateList color;

    public RippleDrawable(ColorStateList color, Drawable content, Drawable mask) {
        super(content != null ? new Drawable[] {content} : new Drawable[0]);
        this.color = color != null ? color : ColorStateList.valueOf(Color.TRANSPARENT);
        this.mask = mask;
    }

    public void setColor(ColorStateList color) {
        this.color = color;
        invalidateSelf();
    }

    public void setRadius(int radius) {}
    @Override public boolean isStateful() { return true; }

    @Override
    protected boolean onStateChange(int[] state) {
        super.onStateChange(state);
        return true;
    }

    @Override
    public Path getDesktopOutline() {
        if (mask == null) {
            return super.getDesktopOutline();
        }
        mask.setBounds(getBounds());
        return mask.getDesktopOutline();
    }

    @Override
    public void draw(Canvas canvas) {
        super.draw(canvas);
        int strength = StateSet.contains(getState(), R.attr.state_pressed) ? 255
            : StateSet.contains(getState(), R.attr.state_focused) ? 255
            : StateSet.contains(getState(), R.attr.state_hovered) ? 128 : 0;
        if (strength == 0) {
            return;
        }
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        int ripple = color.getColorForState(getState(), color.getDefaultColor());
        // Android halves a ripple stronger than half opaque.
        int alpha = Math.min(128, Color.alpha(ripple)) * strength / 255;
        paint.setColor((ripple & 0x00FFFFFF) | (alpha << 24));
        Path outline = getDesktopOutline();
        if (outline != null) {
            canvas.drawPath(outline, paint);
        } else {
            canvas.drawRect(getBounds(), paint);
        }
    }
}
