package androidx.appcompat.widget;

import android.content.Context;
import android.util.AttributeSet;

/** A button under AppCompat's name. */
@android.annotation.Implemented
public class AppCompatButton extends android.widget.Button {
    public AppCompatButton(Context context) {
        super(context);
    }

    public AppCompatButton(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public AppCompatButton(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }
}
