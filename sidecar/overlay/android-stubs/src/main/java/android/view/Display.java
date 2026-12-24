package android.view;

import android.graphics.Point;
import android.graphics.Rect;
import android.util.DisplayMetrics;

/** Overlay of the pinned stub: the screen the settings host gives a plugin. */
@android.annotation.Implemented
public class Display {
    public static final int DEFAULT_DISPLAY = 0;

    public void getSize(Point outSize) {
        if (outSize != null) {
            outSize.set(getWidth(), getHeight());
        }
    }

    public void getRealSize(Point outSize) { getSize(outSize); }

    public void getRectSize(Rect outSize) {
        if (outSize != null) {
            outSize.set(0, 0, getWidth(), getHeight());
        }
    }

    public void getMetrics(DisplayMetrics outMetrics) {
        if (outMetrics != null) {
            outMetrics.setTo(DisplayMetrics.desktop());
        }
    }

    public void getRealMetrics(DisplayMetrics outMetrics) { getMetrics(outMetrics); }
    public int getDisplayId() { return DEFAULT_DISPLAY; }
    public int getRotation() { return 0; }
    public float getRefreshRate() { return 60f; }
    public int getWidth() { return DisplayMetrics.desktop().widthPixels; }
    public int getHeight() { return DisplayMetrics.desktop().heightPixels; }
}
