package android.widget;

import android.content.Context;
import android.view.View;
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi;

/** Overlay of the pinned stub: the short text the app shows at the bottom of the screen. */
@android.annotation.Implemented
public class Toast {
    public static final int LENGTH_SHORT = 0;
    public static final int LENGTH_LONG = 1;

    private CharSequence text = "";
    private int duration = LENGTH_SHORT;

    public Toast(Context context) {}

    public static Toast makeText(Context context, CharSequence text, int duration) {
        Toast toast = new Toast(context);
        toast.text = text != null ? text : "";
        toast.duration = duration;
        return toast;
    }

    public static Toast makeText(Context context, int resId, int duration) {
        return makeText(context, context.getResources().getText(resId), duration);
    }

    public void show() { ShadowUi.INSTANCE.toast(text.toString()); }
    public void cancel() {}
    public void setText(CharSequence s) { text = s != null ? s : ""; }
    public void setDuration(int duration) { this.duration = duration; }
    public int getDuration() { return duration; }
    public void setGravity(int gravity, int xOffset, int yOffset) {}
    public void setMargin(float horizontalMargin, float verticalMargin) {}
    public void setView(View view) {}
    public View getView() { return null; }
}
