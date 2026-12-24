package android.widget;

import android.content.Context;
import android.util.AttributeSet;

/** Overlay of the pinned stub: Android's own check box. */
@android.annotation.Implemented
public class CheckBox extends CompoundButton {
    public CheckBox(Context context) {
        super(context);
    }

    public CheckBox(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public CheckBox(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }

    public CheckBox() {
        super();
    }

    @Override
    protected void applyDefaultStyle(float density) {
        super.applyDefaultStyle(density);
        setButtonDrawable(new android.graphics.drawable.WidgetDrawable(
            android.graphics.drawable.WidgetDrawable.Kind.CHECK_BOX, density));
    }
}
