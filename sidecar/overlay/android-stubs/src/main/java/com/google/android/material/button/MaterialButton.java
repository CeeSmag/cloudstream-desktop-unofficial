package com.google.android.material.button;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.content.res.DesktopTheme;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.InsetDrawable;
import android.graphics.drawable.RippleDrawable;
import android.util.AttributeSet;
import android.view.Gravity;
import android.widget.Button;

/**
 * Overlay of the pinned stub: Material's filled button in the app's colours, with its corners, edge
 * and icon. It paints its background itself until the plugin sets one.
 */
@android.annotation.Implemented
public class MaterialButton extends Button {
    public static final int ICON_GRAVITY_START = 0x1;
    public static final int ICON_GRAVITY_TEXT_START = 0x2;
    public static final int ICON_GRAVITY_END = 0x3;
    public static final int ICON_GRAVITY_TEXT_END = 0x4;
    public static final int ICON_GRAVITY_TOP = 0x10;

    private ColorStateList fill = ColorStateList.valueOf(DesktopTheme.PRIMARY);
    private ColorStateList stroke;
    private ColorStateList ripple = ColorStateList.valueOf(0x3DFFFFFF);
    private int strokeWidth = 0;
    private int cornerRadius;
    private int insetTop;
    private int insetBottom;
    private Drawable icon;
    private ColorStateList iconTint;
    private int iconSize = 0;
    private int iconPadding;
    private int iconGravity = ICON_GRAVITY_START;
    /** Whether the background is this button's own. */
    private boolean ownLook = true;
    private boolean painting = false;

    public MaterialButton(Context context) {
        this(context, null);
    }

    public MaterialButton(Context context, AttributeSet attrs) {
        super(context, attrs);
        float density = getResources().getDisplayMetrics().density;
        cornerRadius = Math.round(8 * density);
        insetTop = Math.round(6 * density);
        insetBottom = insetTop;
        iconPadding = Math.round(4 * density);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            read(values);
        }
        paintLook();
    }

    public MaterialButton(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    @Override
    protected void applyDefaultStyle(float density) {
        setTextSize(14f);
        setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        setTextColor(new ColorStateList(new int[][] {{-android.R.attr.state_enabled}, {}},
            new int[] {0x61E9EAEE, DesktopTheme.ON_PRIMARY}));
        setGravity(Gravity.CENTER);
        setMinWidth(Math.round(88 * density));
        setMinHeight(Math.round(48 * density));
        setPadding(Math.round(16 * density), Math.round(4 * density), Math.round(16 * density), Math.round(4 * density));
        setFocusable(true);
        setClickable(true);
    }

    private void read(DesktopAttributes values) {
        ownLook = !values.has("background");
        fill = or(values.colors("backgroundTint"), fill);
        stroke = or(values.colors("strokeColor"), stroke);
        ripple = or(values.colors("rippleColor"), ripple);
        strokeWidth = or(values.size("strokeWidth"), strokeWidth);
        cornerRadius = or(values.size("cornerRadius"), cornerRadius);
        insetTop = or(values.size("insetTop"), insetTop);
        insetBottom = or(values.size("insetBottom"), insetBottom);
        iconTint = or(values.colors("iconTint"), iconTint);
        iconSize = or(values.size("iconSize"), iconSize);
        iconPadding = or(values.size("iconPadding"), iconPadding);
        iconGravity = or(values.number("iconGravity"), iconGravity);
        icon = values.drawable("icon");
        placeIcon();
    }

    private static <T> T or(T value, T otherwise) { return value != null ? value : otherwise; }

    private void paintLook() {
        if (!ownLook) {
            return;
        }
        GradientDrawable shape = new GradientDrawable();
        shape.setCornerRadius(cornerRadius);
        shape.setColor(fill.isStateful() ? fill : new ColorStateList(new int[][] {{-android.R.attr.state_enabled}, {}},
            new int[] {0x1FE9EAEE, fill.getDefaultColor()}));
        if (strokeWidth > 0 && stroke != null) {
            shape.setStroke(strokeWidth, stroke);
        }
        GradientDrawable mask = new GradientDrawable();
        mask.setCornerRadius(cornerRadius);
        mask.setColor(Color.WHITE);
        painting = true;
        int left = getPaddingLeft();
        int top = getPaddingTop();
        int right = getPaddingRight();
        int bottom = getPaddingBottom();
        setBackground(new InsetDrawable(new RippleDrawable(ripple, shape, mask), 0, insetTop, 0, insetBottom));
        // Material adds the insets to its padding only when they are drawn; the text stays put.
        setPadding(left, top, right, bottom);
        painting = false;
    }

    @Override
    public void setBackground(Drawable background) {
        if (!painting) {
            ownLook = false;
        }
        super.setBackground(background);
    }

    @Override
    public void setBackgroundColor(int color) {
        if (ownLook) {
            setBackgroundTintList(ColorStateList.valueOf(color));
        } else {
            super.setBackgroundColor(color);
        }
    }

    @Override
    public void setBackgroundTintList(ColorStateList tint) {
        if (ownLook && tint != null) {
            fill = tint;
            paintLook();
        } else {
            super.setBackgroundTintList(tint);
        }
    }

    public void setCornerRadius(int cornerRadius) {
        this.cornerRadius = cornerRadius;
        paintLook();
    }

    public int getCornerRadius() { return cornerRadius; }

    public void setStrokeWidth(int strokeWidth) {
        this.strokeWidth = strokeWidth;
        paintLook();
    }

    public int getStrokeWidth() { return strokeWidth; }

    public void setStrokeColor(ColorStateList strokeColor) {
        stroke = strokeColor;
        paintLook();
    }

    public void setStrokeColorResource(int id) { setStrokeColor(getResources().getColorStateList(id, null)); }

    public void setRippleColor(ColorStateList rippleColor) {
        ripple = rippleColor != null ? rippleColor : ColorStateList.valueOf(Color.TRANSPARENT);
        paintLook();
    }

    public void setInsetTop(int insetTop) {
        this.insetTop = insetTop;
        paintLook();
    }

    public void setInsetBottom(int insetBottom) {
        this.insetBottom = insetBottom;
        paintLook();
    }

    // ---- icon ----

    public Drawable getIcon() { return icon; }

    public void setIcon(Drawable icon) {
        this.icon = icon;
        placeIcon();
    }

    public void setIconResource(int iconResourceId) {
        setIcon(iconResourceId == 0 ? null : getResources().getDrawable(iconResourceId, null));
    }

    public void setIconTint(ColorStateList iconTint) {
        this.iconTint = iconTint;
        placeIcon();
    }

    public void setIconSize(int iconSize) {
        this.iconSize = iconSize;
        placeIcon();
    }

    public void setIconPadding(int iconPadding) {
        this.iconPadding = iconPadding;
        placeIcon();
    }

    public void setIconGravity(int iconGravity) {
        this.iconGravity = iconGravity;
        placeIcon();
    }

    private void placeIcon() {
        if (icon == null) {
            setCompoundDrawables(null, null, null, null);
            return;
        }
        int wide = iconSize > 0 ? iconSize : icon.getIntrinsicWidth();
        int tall = iconSize > 0 ? iconSize : icon.getIntrinsicHeight();
        icon.setBounds(0, 0, wide, tall);
        icon.setTintList(iconTint != null ? iconTint : getTextColors());
        setCompoundDrawablePadding(getText().length() > 0 ? iconPadding : 0);
        boolean after = iconGravity == ICON_GRAVITY_END || iconGravity == ICON_GRAVITY_TEXT_END;
        boolean above = iconGravity >= ICON_GRAVITY_TOP;
        setCompoundDrawables(after || above ? null : icon, above ? icon : null, after ? icon : null, null);
    }
}
