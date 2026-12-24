package android.graphics.drawable;

import android.content.res.Resources;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.view.Gravity;

@android.annotation.Implemented
public class BitmapDrawable extends Drawable {
    private final Bitmap bitmap;
    /** Pixels on screen per pixel of the picture. */
    private final float scale;
    private int gravity = Gravity.FILL;

    public BitmapDrawable(Resources res, Bitmap bitmap) {
        this(bitmap, 1f);
    }

    public BitmapDrawable(Bitmap bitmap) {
        this(bitmap, 1f);
    }

    /** Desktop: a picture made for another screen density. */
    public BitmapDrawable(Bitmap bitmap, float scale) {
        this.bitmap = bitmap;
        this.scale = scale;
    }

    public final Bitmap getBitmap() { return bitmap; }

    public void setGravity(int gravity) {
        this.gravity = gravity;
        invalidateSelf();
    }

    @Override public int getIntrinsicWidth() { return bitmap != null ? Math.round(bitmap.getWidth() * scale) : -1; }
    @Override public int getIntrinsicHeight() { return bitmap != null ? Math.round(bitmap.getHeight() * scale) : -1; }

    @Override
    public void draw(Canvas canvas) {
        if (bitmap == null || bitmap.isRecycled()) {
            return;
        }
        Paint paint = new Paint(Paint.FILTER_BITMAP_FLAG);
        paint.setAlpha(getAlpha());
        paint.setColorFilter(effectiveFilter());
        Rect placed = new Rect();
        Gravity.apply(gravity, getIntrinsicWidth(), getIntrinsicHeight(), getBounds(), placed);
        canvas.drawBitmap(bitmap, null, new RectF(placed), paint);
    }
}
