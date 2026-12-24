package androidx.appcompat.widget;

import android.content.Context;
import android.util.AttributeSet;

/** An image view under AppCompat's name. */
@android.annotation.Implemented
public class AppCompatImageView extends android.widget.ImageView {
    public AppCompatImageView(Context context) {
        super(context);
    }

    public AppCompatImageView(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public AppCompatImageView(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }
}
