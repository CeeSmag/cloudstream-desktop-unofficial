package android.widget;

import android.content.Context;
import android.util.AttributeSet;

/** A button that says whether it is on. */
@android.annotation.Implemented
public class ToggleButton extends CompoundButton {
    public ToggleButton(Context context) {
        super(context);
    }

    public ToggleButton(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public ToggleButton(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }

    private CharSequence textOn;
    private CharSequence textOff;

    @Override
    protected void applyDefaultStyle(float density) {
        super.applyDefaultStyle(density);
        setGravity(android.view.Gravity.CENTER);
        setMinHeight(Math.round(48 * density));
        setMinWidth(Math.round(64 * density));
        setBackground(android.content.res.DesktopTheme.holoButton(density));
        setText("OFF");
    }

    public CharSequence getTextOn() { return textOn != null ? textOn : "ON"; }
    public CharSequence getTextOff() { return textOff != null ? textOff : "OFF"; }

    public void setTextOn(CharSequence text) {
        textOn = text;
        setText(isChecked() ? getTextOn() : getTextOff());
    }

    public void setTextOff(CharSequence text) {
        textOff = text;
        setText(isChecked() ? getTextOn() : getTextOff());
    }

    @Override
    public void setChecked(boolean checked) {
        super.setChecked(checked);
        setText(checked ? getTextOn() : getTextOff());
    }
}
