package android.widget;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Matrix;
import android.graphics.PorterDuff;
import android.graphics.drawable.BitmapDrawable;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;
import android.view.View;

/** Overlay of the pinned {@code ImageView} stub: a drawable, scaled as Android's scale types say. */
@android.annotation.Implemented
public class ImageView extends View {
    public enum ScaleType { MATRIX, FIT_XY, FIT_START, FIT_CENTER, FIT_END, CENTER, CENTER_CROP, CENTER_INSIDE }

    private Drawable drawable;
    private ScaleType scaleType = ScaleType.FIT_CENTER;
    private Matrix matrix = new Matrix();
    private ColorStateList tint;
    private PorterDuff.Mode tintMode;
    private ColorFilter colorFilter;
    private boolean adjustViewBounds = false;
    private int maxWidth = Integer.MAX_VALUE;
    private int maxHeight = Integer.MAX_VALUE;

    public ImageView() {
        this(null);
    }

    public ImageView(Context context) {
        this(context, (AttributeSet) null);
    }

    public ImageView(Context context, Object attrs) {
        this(context, attrs instanceof AttributeSet ? (AttributeSet) attrs : null);
    }

    public ImageView(Context context, AttributeSet attrs) {
        super(context, attrs);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values == null) {
            return;
        }
        Integer scale = values.number("scaleType");
        if (scale != null && scale >= 0 && scale < ScaleType.values().length) {
            scaleType = ScaleType.values()[scale];
        }
        Boolean adjust = values.flag("adjustViewBounds");
        adjustViewBounds = adjust != null && adjust;
        Integer wide = values.size("maxWidth");
        maxWidth = wide != null ? wide : Integer.MAX_VALUE;
        Integer tall = values.size("maxHeight");
        maxHeight = tall != null ? tall : Integer.MAX_VALUE;
        tint = values.colors("tint");
        Drawable source = values.drawable("src");
        setImageDrawable(source != null ? source : values.drawable("srcCompat"));
    }

    public ImageView(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public ImageView(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this(context, attrs);
    }

    public Drawable getDrawable() { return drawable; }

    public void setImageDrawable(Drawable newDrawable) {
        if (drawable == newDrawable) {
            return;
        }
        if (drawable != null) {
            drawable.setCallback(null);
        }
        drawable = newDrawable;
        if (drawable != null) {
            drawable.setCallback(this);
            drawable.setState(getDrawableState());
            applyColours();
        }
        requestLayout();
    }

    public void setImageBitmap(Bitmap bm) {
        setImageDrawable(bm == null ? null : new BitmapDrawable(getResources(), bm));
    }

    public void setImageResource(int resId) {
        setImageDrawable(resId == 0 ? null : getResources().getDrawable(resId, null));
    }

    public void setImageURI(android.net.Uri uri) {}

    public void setImageTintList(ColorStateList tint) {
        this.tint = tint;
        applyColours();
    }

    public ColorStateList getImageTintList() { return tint; }

    public void setImageTintMode(PorterDuff.Mode mode) {
        tintMode = mode;
        applyColours();
    }

    public final void setColorFilter(int color) { setColorFilter(color, PorterDuff.Mode.SRC_ATOP); }

    public final void setColorFilter(int color, PorterDuff.Mode mode) {
        setColorFilter(new android.graphics.PorterDuffColorFilter(color, mode));
    }

    public void setColorFilter(ColorFilter filter) {
        colorFilter = filter;
        applyColours();
    }

    public final void clearColorFilter() { setColorFilter((ColorFilter) null); }

    private void applyColours() {
        if (drawable != null) {
            if (tint != null || tintMode != null) {
                drawable.setTintList(tint);
                drawable.setTintMode(tintMode);
            }
            drawable.setColorFilter(colorFilter);
        }
        invalidate();
    }

    public void setImageAlpha(int alpha) {
        if (drawable != null) {
            drawable.setAlpha(alpha);
        }
    }

    public ScaleType getScaleType() { return scaleType; }

    public void setScaleType(ScaleType scaleType) {
        this.scaleType = scaleType;
        invalidate();
    }

    public void setImageMatrix(Matrix matrix) {
        this.matrix = new Matrix(matrix);
        invalidate();
    }

    public Matrix getImageMatrix() { return matrix; }

    public void setAdjustViewBounds(boolean adjustViewBounds) {
        this.adjustViewBounds = adjustViewBounds;
        if (adjustViewBounds) {
            scaleType = ScaleType.FIT_CENTER;
        }
        requestLayout();
    }

    public void setMaxWidth(int maxWidth) {
        this.maxWidth = maxWidth;
        requestLayout();
    }

    public void setMaxHeight(int maxHeight) {
        this.maxHeight = maxHeight;
        requestLayout();
    }

    public void setCropToPadding(boolean cropToPadding) {}

    @Override
    protected void drawableStateChanged() {
        super.drawableStateChanged();
        if (drawable != null && drawable.isStateful()) {
            drawable.setState(getDrawableState());
        }
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int own = drawable != null ? Math.max(1, drawable.getIntrinsicWidth()) : 0;
        int tall = drawable != null ? Math.max(1, drawable.getIntrinsicHeight()) : 0;
        int across = mPaddingLeft + mPaddingRight;
        int down = mPaddingTop + mPaddingBottom;
        int width = resolveSize(Math.max(Math.min(own + across, maxWidth), getSuggestedMinimumWidth()), widthMeasureSpec);
        int height = resolveSize(Math.max(Math.min(tall + down, maxHeight), getSuggestedMinimumHeight()), heightMeasureSpec);
        if (adjustViewBounds && own > 0 && tall > 0) {
            boolean openHeight = MeasureSpec.getMode(heightMeasureSpec) != MeasureSpec.EXACTLY;
            boolean openWidth = MeasureSpec.getMode(widthMeasureSpec) != MeasureSpec.EXACTLY;
            float shape = (float) own / tall;
            if (openHeight) {
                int wanted = Math.min(maxHeight, Math.round((width - across) / shape) + down);
                height = resolveSize(wanted, heightMeasureSpec);
            } else if (openWidth) {
                width = resolveSize(Math.min(maxWidth, Math.round((height - down) * shape) + across), widthMeasureSpec);
            }
        }
        setMeasuredDimension(width, height);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        int roomX = getWidth() - mPaddingLeft - mPaddingRight;
        int roomY = getHeight() - mPaddingTop - mPaddingBottom;
        if (drawable == null || roomX <= 0 || roomY <= 0) {
            return;
        }
        int own = drawable.getIntrinsicWidth();
        int tall = drawable.getIntrinsicHeight();
        int saved = canvas.save();
        canvas.translate(mPaddingLeft, mPaddingTop);
        if (own <= 0 || tall <= 0 || scaleType == ScaleType.FIT_XY) {
            drawable.setBounds(0, 0, roomX, roomY);
        } else {
            drawable.setBounds(0, 0, own, tall);
            canvas.clipRect(0, 0, roomX, roomY);
            canvas.concat(placed(own, tall, roomX, roomY));
        }
        drawable.draw(canvas);
        canvas.restoreToCount(saved);
    }

    private Matrix placed(float own, float tall, float roomX, float roomY) {
        if (scaleType == ScaleType.MATRIX) {
            return matrix;
        }
        float fit = Math.min(roomX / own, roomY / tall);
        float scale;
        switch (scaleType) {
            case CENTER: scale = 1f; break;
            case CENTER_CROP: scale = Math.max(roomX / own, roomY / tall); break;
            case CENTER_INSIDE: scale = Math.min(1f, fit); break;
            default: scale = fit;
        }
        float spareX = roomX - own * scale;
        float spareY = roomY - tall * scale;
        float share = scaleType == ScaleType.FIT_START ? 0f : scaleType == ScaleType.FIT_END ? 1f : 0.5f;
        Matrix result = new Matrix();
        result.setScale(scale, scale);
        result.postTranslate(Math.round(spareX * share), Math.round(spareY * share));
        return result;
    }
}
