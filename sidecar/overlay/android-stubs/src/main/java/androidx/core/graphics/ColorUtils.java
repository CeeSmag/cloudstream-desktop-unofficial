package androidx.core.graphics;

import android.graphics.Color;

/** Mixes colours. */
@android.annotation.Implemented
public final class ColorUtils {
    private ColorUtils() {}

    public static int setAlphaComponent(int color, int alpha) {
        if (alpha < 0 || alpha > 255) {
            throw new IllegalArgumentException("alpha must be between 0 and 255.");
        }
        return color & 0x00ffffff | alpha << 24;
    }

    public static int blendARGB(int color1, int color2, float ratio) {
        float other = 1f - ratio;
        return Color.argb(Math.round(Color.alpha(color1) * other + Color.alpha(color2) * ratio),
            Math.round(Color.red(color1) * other + Color.red(color2) * ratio),
            Math.round(Color.green(color1) * other + Color.green(color2) * ratio),
            Math.round(Color.blue(color1) * other + Color.blue(color2) * ratio));
    }

    private static double channel(int value) {
        double part = value / 255.0;
        return part < 0.04045 ? part / 12.92 : Math.pow((part + 0.055) / 1.055, 2.4);
    }

    public static double calculateLuminance(int color) {
        return 0.2126 * channel(Color.red(color)) + 0.7152 * channel(Color.green(color)) + 0.0722 * channel(Color.blue(color));
    }
}
