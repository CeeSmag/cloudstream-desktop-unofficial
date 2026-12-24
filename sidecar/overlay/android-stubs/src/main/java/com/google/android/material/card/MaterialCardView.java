package com.google.android.material.card;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.util.AttributeSet;
import androidx.cardview.widget.CardView;

/** Material's card, which can have an edge and be checked. */
@android.annotation.Implemented
public class MaterialCardView extends CardView implements android.widget.Checkable {
    private ColorStateList stroke = ColorStateList.valueOf(0);
    private int strokeWidth = 0;
    private boolean checked = false;

    public MaterialCardView(Context context) {
        this(context, null);
    }

    public MaterialCardView(Context context, AttributeSet attrs) {
        super(context, attrs);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            ColorStateList color = values.colors("strokeColor");
            stroke = color != null ? color : stroke;
            Integer width = values.size("strokeWidth");
            strokeWidth = width != null ? width : 0;
        }
        edge();
    }

    public MaterialCardView(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    private void edge() {
        card().setStroke(strokeWidth, stroke);
        invalidate();
    }

    public void setStrokeColor(int strokeColor) { setStrokeColor(ColorStateList.valueOf(strokeColor)); }

    public void setStrokeColor(ColorStateList strokeColor) {
        stroke = strokeColor;
        edge();
    }

    public int getStrokeColor() { return stroke.getDefaultColor(); }

    public void setStrokeWidth(int strokeWidth) {
        this.strokeWidth = strokeWidth;
        edge();
    }

    public int getStrokeWidth() { return strokeWidth; }
    @Override public boolean isChecked() { return checked; }

    @Override
    public void setChecked(boolean checked) {
        this.checked = checked;
        setActivated(checked);
    }

    @Override public void toggle() { setChecked(!checked); }
    public void setCheckable(boolean checkable) {}
}
