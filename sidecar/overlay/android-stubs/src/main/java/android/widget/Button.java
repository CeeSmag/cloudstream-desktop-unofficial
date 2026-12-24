package android.widget;

import android.content.Context;
import android.content.res.DesktopTheme;
import android.util.AttributeSet;
import android.view.Gravity;

/** Overlay of the pinned {@code Button} stub, with the app's {@code buttonStyle} (Android's Holo button). */
@android.annotation.Implemented
public class Button extends TextView {
    public Button() {}

    public Button(Context context) {
        super(context);
    }

    public Button(Context context, Object attrs) {
        super(context, attrs);
    }

    public Button(Context context, Object attrs, int defStyleAttr) {
        super(context, attrs);
    }

    public Button(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public Button(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }

    public Button(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        super(context, attrs);
    }

    @Override
    protected void applyDefaultStyle(float density) {
        setTextSize(18f);
        setGravity(Gravity.CENTER);
        setMinWidth(Math.round(64 * density));
        setMinHeight(Math.round(48 * density));
        setBackground(DesktopTheme.holoButton(density));
        setFocusable(true);
        setClickable(true);
    }
}
