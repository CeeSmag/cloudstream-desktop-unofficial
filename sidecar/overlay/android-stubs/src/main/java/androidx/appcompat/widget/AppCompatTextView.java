package androidx.appcompat.widget;

import android.content.Context;
import android.util.AttributeSet;

/** A text view under AppCompat's name. */
@android.annotation.Implemented
public class AppCompatTextView extends android.widget.TextView {
    public AppCompatTextView(Context context) {
        super(context);
    }

    public AppCompatTextView(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public AppCompatTextView(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }
}
