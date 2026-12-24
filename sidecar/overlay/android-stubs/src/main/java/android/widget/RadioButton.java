package android.widget;

import android.content.Context;
import android.util.AttributeSet;

/** Overlay of the pinned stub: once on, only another one of its group turns it off. */
@android.annotation.Implemented
public class RadioButton extends CompoundButton {
    public RadioButton(Context context) {
        super(context);
    }

    public RadioButton(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public RadioButton(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }

    public RadioButton() {
        super();
    }

    @Override
    protected void applyDefaultStyle(float density) {
        super.applyDefaultStyle(density);
        setButtonDrawable(new android.graphics.drawable.WidgetDrawable(
            android.graphics.drawable.WidgetDrawable.Kind.RADIO, density));
    }

    @Override
    public void toggle() {
        if (!isChecked()) {
            super.toggle();
        }
    }
}
