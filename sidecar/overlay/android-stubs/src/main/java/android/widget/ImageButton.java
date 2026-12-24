package android.widget;

import android.content.Context;
import android.content.res.DesktopTheme;
import android.util.AttributeSet;

@android.annotation.Implemented
public class ImageButton extends ImageView {
    public ImageButton() {
        this(null);
    }

    public ImageButton(Context context) {
        this(context, null);
    }

    public ImageButton(Context context, AttributeSet attrs) {
        super(context, attrs);
        setClickable(true);
        if (attrs == null) {
            float density = getResources().getDisplayMetrics().density;
            setScaleType(ScaleType.CENTER);
            setBackground(DesktopTheme.holoButton(density));
        }
    }

    public ImageButton(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }
}
