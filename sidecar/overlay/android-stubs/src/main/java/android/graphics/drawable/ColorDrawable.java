package android.graphics.drawable;

import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;

@android.annotation.Implemented
public class ColorDrawable extends Drawable {
    private int color = Color.TRANSPARENT;

    public ColorDrawable() {}

    public ColorDrawable(int color) {
        this.color = color;
    }

    public int getColor() { return color; }

    public void setColor(int color) {
        this.color = color;
        invalidateSelf();
    }

    @Override
    public void draw(Canvas canvas) {
        int drawn = Color.multiplyAlpha(color, getAlpha());
        if (Color.alpha(drawn) == 0 && effectiveFilter() == null) {
            return;
        }
        Paint paint = new Paint();
        paint.setColor(drawn);
        paint.setColorFilter(effectiveFilter());
        canvas.drawRect(getBounds(), paint);
    }

    @Override
    public ConstantState getConstantState() {
        int copied = color;
        return new ConstantState() {
            @Override
            public Drawable newDrawable() {
                return new ColorDrawable(copied);
            }
        };
    }
}
