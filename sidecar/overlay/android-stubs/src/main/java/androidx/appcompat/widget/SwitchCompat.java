package androidx.appcompat.widget;

import android.content.Context;
import android.util.AttributeSet;

/** AppCompat's switch, drawn as Android's own. */
@android.annotation.Implemented
public class SwitchCompat extends android.widget.Switch {
    public SwitchCompat(Context context) {
        super(context);
    }

    public SwitchCompat(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public SwitchCompat(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }
}
