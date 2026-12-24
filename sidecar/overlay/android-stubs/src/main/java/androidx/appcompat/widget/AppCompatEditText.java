package androidx.appcompat.widget;

import android.content.Context;
import android.util.AttributeSet;

/** A text field under AppCompat's name. */
@android.annotation.Implemented
public class AppCompatEditText extends android.widget.EditText {
    public AppCompatEditText(Context context) {
        super(context);
    }

    public AppCompatEditText(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public AppCompatEditText(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }
}
