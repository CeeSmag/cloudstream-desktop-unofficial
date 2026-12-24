package androidx.cardview.widget;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.graphics.drawable.GradientDrawable;
import android.util.AttributeSet;
import android.widget.FrameLayout;

/** A frame with round corners and a shadow. */
@android.annotation.Implemented
public class CardView extends FrameLayout {
    private final GradientDrawable card = new GradientDrawable();
    private ColorStateList color;
    private float radius;

    public CardView(Context context) {
        this(context, null);
    }

    public CardView(Context context, AttributeSet attrs) {
        super(context, attrs);
        float density = getResources().getDisplayMetrics().density;
        color = ColorStateList.valueOf(defaultColor());
        radius = 2f * density;
        setElevation(2f * density);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            read(values);
        }
        look();
    }

    public CardView(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    protected int defaultColor() { return 0xFF424242; }

    private void read(DesktopAttributes values) {
        ColorStateList background = values.colors("cardBackgroundColor");
        color = background != null ? background : color;
        Float corner = values.pixels("cardCornerRadius");
        radius = corner != null ? corner : radius;
        Float lift = values.pixels("cardElevation");
        if (lift != null) {
            setElevation(lift);
        }
        Integer all = values.size("contentPadding");
        if (all != null) {
            setPadding(all, all, all, all);
        }
    }

    private void look() {
        int left = getPaddingLeft();
        int top = getPaddingTop();
        int right = getPaddingRight();
        int bottom = getPaddingBottom();
        card.setColor(color);
        card.setCornerRadius(radius);
        setBackground(card);
        setPadding(left, top, right, bottom);
        setClipToOutline(true);
        invalidate();
    }

    protected final GradientDrawable card() { return card; }

    public void setCardBackgroundColor(int color) { setCardBackgroundColor(ColorStateList.valueOf(color)); }

    public void setCardBackgroundColor(ColorStateList color) {
        this.color = color;
        look();
    }

    public ColorStateList getCardBackgroundColor() { return color; }

    public void setRadius(float radius) {
        this.radius = radius;
        look();
    }

    public float getRadius() { return radius; }
    public void setCardElevation(float elevation) { setElevation(elevation); }
    public float getCardElevation() { return getElevation(); }
    public void setMaxCardElevation(float maxElevation) {}
    public void setUseCompatPadding(boolean useCompatPadding) {}
    public void setPreventCornerOverlap(boolean preventCornerOverlap) {}
    public void setContentPadding(int left, int top, int right, int bottom) { setPadding(left, top, right, bottom); }
}
