package android.graphics.drawable;

import android.content.res.ColorStateList;
import android.content.res.DesktopTheme;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;

/**
 * The parts of Android's own widgets, drawn at the sizes its picture files have: check box, radio
 * button, switch, the line below a text field. Desktop only.
 */
public final class WidgetDrawable extends Drawable {
    public enum Kind { CHECK_BOX, RADIO, TEXT_FIELD, SPINNER, CHECK_MARK }

    private static final ColorStateList CONTROL = new ColorStateList(
        new int[][] {{android.R.attr.state_checked}, {android.R.attr.state_focused}, {}},
        new int[] {DesktopTheme.PRIMARY, DesktopTheme.PRIMARY, DesktopTheme.ICON});

    private final Kind kind;
    private final float density;
    private ColorStateList tint = CONTROL;

    public WidgetDrawable(Kind kind, float density) {
        this.kind = kind;
        this.density = density;
    }

    @Override
    public void setTintList(ColorStateList tint) {
        this.tint = tint != null ? tint : CONTROL;
        invalidateSelf();
    }

    @Override public boolean isStateful() { return true; }
    @Override protected boolean onStateChange(int[] state) { return true; }

    private int size() { return kind == Kind.CHECK_BOX || kind == Kind.RADIO ? Math.round(32 * density) : -1; }
    @Override public int getIntrinsicWidth() { return size(); }
    @Override public int getIntrinsicHeight() { return size(); }

    @Override
    public boolean getPadding(Rect padding) {
        if (kind == Kind.TEXT_FIELD) {
            padding.set(Math.round(4 * density), Math.round(10 * density), Math.round(4 * density), Math.round(11 * density));
            return true;
        }
        if (kind == Kind.SPINNER) {
            padding.set(Math.round(8 * density), 0, Math.round(32 * density), 0);
            return true;
        }
        return super.getPadding(padding);
    }

    private boolean has(int state) { return android.util.StateSet.contains(getState(), state); }

    private Paint paint(Paint.Style style, float width) {
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        int color = tint.getColorForState(getState(), tint.getDefaultColor());
        int alpha = has(android.R.attr.state_enabled) || getState().length == 0 ? getAlpha() : getAlpha() * 77 / 255;
        paint.setColor(Color.multiplyAlpha(color, alpha));
        paint.setStyle(style);
        paint.setStrokeWidth(width * density);
        return paint;
    }

    @Override
    public void draw(Canvas canvas) {
        switch (kind) {
            case CHECK_BOX: drawCheckBox(canvas); break;
            case RADIO: drawRadio(canvas); break;
            case SPINNER: drawArrow(canvas); break;
            case CHECK_MARK: drawTick(canvas, paint(Paint.Style.STROKE, 2f), 24f); break;
            default: drawLine(canvas);
        }
    }

    /** A box around the middle, {@code size} dp wide. */
    private RectF middle(float size) {
        Rect b = getBounds();
        float half = size * density / 2f;
        return new RectF(b.exactCenterX() - half, b.exactCenterY() - half, b.exactCenterX() + half, b.exactCenterY() + half);
    }

    private void drawCheckBox(Canvas canvas) {
        float corner = 2f * density;
        if (!has(android.R.attr.state_checked)) {
            canvas.drawRoundRect(middle(16f), corner / 2f, corner / 2f, paint(Paint.Style.STROKE, 2f));
            return;
        }
        canvas.drawRoundRect(middle(18f), corner, corner, paint(Paint.Style.FILL, 0f));
        Paint tick = new Paint(Paint.ANTI_ALIAS_FLAG);
        tick.setColor(Color.WHITE);
        tick.setStyle(Paint.Style.STROKE);
        tick.setStrokeWidth(2f * density);
        drawTick(canvas, tick, 18f);
    }

    /** Material's check mark, in a box {@code size} dp wide. */
    private void drawTick(Canvas canvas, Paint paint, float size) {
        RectF box = middle(size);
        float unit = box.width() / 18f;
        Path tick = new Path();
        tick.moveTo(box.left + 3.4f * unit, box.top + 9.4f * unit);
        tick.lineTo(box.left + 7f * unit, box.top + 13f * unit);
        tick.lineTo(box.left + 15f * unit, box.top + 5f * unit);
        canvas.drawPath(tick, paint);
    }

    private void drawRadio(Canvas canvas) {
        canvas.drawOval(middle(18f), paint(Paint.Style.STROKE, 2f));
        if (has(android.R.attr.state_checked)) {
            canvas.drawOval(middle(10f), paint(Paint.Style.FILL, 0f));
        }
    }

    private void drawArrow(Canvas canvas) {
        Rect b = getBounds();
        float x = b.right - 16f * density;
        float y = b.exactCenterY();
        Path arrow = new Path();
        arrow.moveTo(x - 5f * density, y - 2.5f * density);
        arrow.lineTo(x + 5f * density, y - 2.5f * density);
        arrow.lineTo(x, y + 2.5f * density);
        arrow.close();
        canvas.drawPath(arrow, paint(Paint.Style.FILL, 0f));
    }

    private void drawLine(Canvas canvas) {
        Rect b = getBounds();
        float thick = (has(android.R.attr.state_focused) ? 2f : 1f) * density;
        float bottom = b.bottom - 7f * density;
        canvas.drawRect(b.left + 4f * density, bottom - thick, b.right - 4f * density, bottom, paint(Paint.Style.FILL, 0f));
    }
}
