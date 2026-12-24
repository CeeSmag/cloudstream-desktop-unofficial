package android.widget;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;
import android.view.Gravity;

/** Overlay of the pinned {@code CompoundButton} stub: a button that is on or off, with its mark drawn. */
@android.annotation.Implemented
public abstract class CompoundButton extends Button implements Checkable {
    private static final int[] CHECKED = {android.R.attr.state_checked};

    public interface OnCheckedChangeListener {
        void onCheckedChanged(CompoundButton buttonView, boolean isChecked);
    }

    private boolean checked = false;
    private boolean telling = false;
    private Drawable buttonDrawable;
    private ColorStateList buttonTint;
    public OnCheckedChangeListener checkedChangeListener;
    /** The group a radio button is in, told before the plugin. */
    OnCheckedChangeListener groupListener;

    public CompoundButton() {
        this(null);
    }

    public CompoundButton(Context context) {
        this(context, null);
    }

    public CompoundButton(Context context, AttributeSet attrs) {
        super(context, attrs);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values == null) {
            return;
        }
        Drawable own = values.has("button") ? values.drawable("button") : buttonDrawable;
        if (own != buttonDrawable) {
            setButtonDrawable(own);
        }
        ColorStateList tint = values.colors("buttonTint");
        if (tint != null) {
            setButtonTintList(tint);
        }
        Boolean on = values.flag("checked");
        setChecked(on != null && on);
    }

    public CompoundButton(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    @Override
    protected void applyDefaultStyle(float density) {
        setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        setFocusable(true);
        setClickable(true);
    }

    @Override public boolean isChecked() { return checked; }

    @Override
    public void setChecked(boolean checked) {
        if (this.checked == checked) {
            return;
        }
        this.checked = checked;
        refreshDrawableState();
        // A listener that sets the button back must not be told of that, as on Android.
        if (telling) {
            return;
        }
        telling = true;
        try {
            if (groupListener != null) {
                groupListener.onCheckedChanged(this, checked);
            }
            if (checkedChangeListener != null) {
                checkedChangeListener.onCheckedChanged(this, checked);
            }
        } finally {
            telling = false;
        }
    }

    @Override public void toggle() { setChecked(!checked); }
    public void setOnCheckedChangeListener(OnCheckedChangeListener listener) { checkedChangeListener = listener; }
    public OnCheckedChangeListener getOnCheckedChangeListener() { return checkedChangeListener; }

    @Override
    public boolean performClick() {
        toggle();
        super.performClick();
        return true;
    }

    public Drawable getButtonDrawable() { return buttonDrawable; }

    public void setButtonDrawable(Drawable drawable) {
        buttonDrawable = drawable;
        if (drawable != null) {
            drawable.setCallback(this);
            drawable.setState(getDrawableState());
            if (buttonTint != null) {
                drawable.setTintList(buttonTint);
            }
        }
        requestLayout();
    }

    public void setButtonDrawable(int resId) {
        setButtonDrawable(resId == 0 ? null : getResources().getDrawable(resId, null));
    }

    public void setButtonTintList(ColorStateList tint) {
        buttonTint = tint;
        if (buttonDrawable != null) {
            buttonDrawable.setTintList(tint);
        }
        invalidate();
    }

    public ColorStateList getButtonTintList() { return buttonTint; }

    @Override
    protected int[] onCreateDrawableState(int extraSpace) {
        int[] state = super.onCreateDrawableState(extraSpace + 1);
        return checked ? mergeDrawableStates(state, CHECKED) : state;
    }

    @Override
    protected void drawableStateChanged() {
        super.drawableStateChanged();
        if (buttonDrawable != null) {
            buttonDrawable.setState(getDrawableState());
        }
    }

    @Override
    public int getCompoundPaddingLeft() {
        return super.getCompoundPaddingLeft() + (buttonDrawable != null ? Math.max(0, buttonDrawable.getIntrinsicWidth()) : 0);
    }

    @Override
    protected int getSuggestedMinimumHeight() {
        return Math.max(super.getSuggestedMinimumHeight(), buttonDrawable != null ? buttonDrawable.getIntrinsicHeight() : 0);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        if (buttonDrawable != null) {
            int height = Math.max(0, buttonDrawable.getIntrinsicHeight());
            int width = Math.max(0, buttonDrawable.getIntrinsicWidth());
            int vertical = getGravity() & Gravity.VERTICAL_GRAVITY_MASK;
            int top = vertical == Gravity.BOTTOM ? getHeight() - height
                : vertical == Gravity.CENTER_VERTICAL ? (getHeight() - height) / 2 : 0;
            buttonDrawable.setBounds(0, top, width, top + height);
            buttonDrawable.draw(canvas);
        }
        super.onDraw(canvas);
    }
}
