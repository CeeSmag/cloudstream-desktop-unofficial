package android.graphics;

import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/** Android's packed ARGB colours, with its rules for reading colour names and {@code #rgb} texts. */
@android.annotation.Implemented
public class Color {
    public static final int BLACK = 0xFF000000;
    public static final int DKGRAY = 0xFF444444;
    public static final int GRAY = 0xFF888888;
    public static final int LTGRAY = 0xFFCCCCCC;
    public static final int WHITE = 0xFFFFFFFF;
    public static final int RED = 0xFFFF0000;
    public static final int GREEN = 0xFF00FF00;
    public static final int BLUE = 0xFF0000FF;
    public static final int YELLOW = 0xFFFFFF00;
    public static final int CYAN = 0xFF00FFFF;
    public static final int MAGENTA = 0xFFFF00FF;
    public static final int TRANSPARENT = 0;

    private static final Map<String, Integer> NAMES = new HashMap<>();

    static {
        NAMES.put("black", BLACK);
        NAMES.put("darkgray", DKGRAY);
        NAMES.put("gray", GRAY);
        NAMES.put("lightgray", LTGRAY);
        NAMES.put("white", WHITE);
        NAMES.put("red", RED);
        NAMES.put("green", GREEN);
        NAMES.put("blue", BLUE);
        NAMES.put("yellow", YELLOW);
        NAMES.put("cyan", CYAN);
        NAMES.put("magenta", MAGENTA);
        NAMES.put("aqua", 0xFF00FFFF);
        NAMES.put("fuchsia", 0xFFFF00FF);
        NAMES.put("darkgrey", DKGRAY);
        NAMES.put("grey", GRAY);
        NAMES.put("lightgrey", LTGRAY);
        NAMES.put("lime", 0xFF00FF00);
        NAMES.put("maroon", 0xFF800000);
        NAMES.put("navy", 0xFF000080);
        NAMES.put("olive", 0xFF808000);
        NAMES.put("purple", 0xFF800080);
        NAMES.put("silver", 0xFFC0C0C0);
        NAMES.put("teal", 0xFF008080);
    }

    public Color() {}

    public static int alpha(int color) { return color >>> 24; }
    public static int red(int color) { return (color >> 16) & 0xFF; }
    public static int green(int color) { return (color >> 8) & 0xFF; }
    public static int blue(int color) { return color & 0xFF; }

    public static int rgb(int red, int green, int blue) {
        return 0xFF000000 | (red << 16) | (green << 8) | blue;
    }

    public static int rgb(float red, float green, float blue) {
        return argb(1f, red, green, blue);
    }

    public static int argb(int alpha, int red, int green, int blue) {
        return (alpha << 24) | (red << 16) | (green << 8) | blue;
    }

    public static int argb(float alpha, float red, float green, float blue) {
        return argb(channel(alpha), channel(red), channel(green), channel(blue));
    }

    private static int channel(float value) {
        return Math.max(0, Math.min(255, (int) (value * 255f + 0.5f)));
    }

    /** {@code #RRGGBB}, {@code #AARRGGBB} or a colour name; anything else is refused, as on Android. */
    public static int parseColor(String colorString) {
        if (colorString != null && colorString.startsWith("#")) {
            long color;
            try {
                color = Long.parseLong(colorString.substring(1), 16);
            } catch (NumberFormatException notHex) {
                throw new IllegalArgumentException("Unknown color", notHex);
            }
            if (colorString.length() == 7) {
                return (int) (color | 0x00000000FF000000L);
            }
            if (colorString.length() == 9) {
                return (int) color;
            }
            throw new IllegalArgumentException("Unknown color");
        }
        Integer named = colorString != null ? NAMES.get(colorString.toLowerCase(Locale.ROOT)) : null;
        if (named == null) {
            throw new IllegalArgumentException("Unknown color");
        }
        return named;
    }

    /** {@code hsv}: hue 0..360, saturation and value 0..1. */
    public static void RGBToHSV(int red, int green, int blue, float[] hsv) {
        float max = Math.max(red, Math.max(green, blue));
        float min = Math.min(red, Math.min(green, blue));
        float delta = max - min;
        float hue = 0f;
        if (delta > 0f) {
            if (max == red) {
                hue = 60f * ((green - blue) / delta);
            } else if (max == green) {
                hue = 60f * ((blue - red) / delta + 2f);
            } else {
                hue = 60f * ((red - green) / delta + 4f);
            }
        }
        hsv[0] = hue < 0f ? hue + 360f : hue;
        hsv[1] = max <= 0f ? 0f : delta / max;
        hsv[2] = max / 255f;
    }

    public static void colorToHSV(int color, float[] hsv) {
        RGBToHSV(red(color), green(color), blue(color), hsv);
    }

    public static int HSVToColor(float[] hsv) {
        return HSVToColor(0xFF, hsv);
    }

    public static int HSVToColor(int alpha, float[] hsv) {
        float hue = ((hsv[0] % 360f) + 360f) % 360f / 60f;
        float value = Math.max(0f, Math.min(1f, hsv[2]));
        float chroma = value * Math.max(0f, Math.min(1f, hsv[1]));
        float second = chroma * (1f - Math.abs(hue % 2f - 1f));
        float base = value - chroma;
        float[][] sectors = {
            {chroma, second, 0f}, {second, chroma, 0f}, {0f, chroma, second},
            {0f, second, chroma}, {second, 0f, chroma}, {chroma, 0f, second},
        };
        float[] rgb = sectors[Math.min(5, (int) hue)];
        return argb(alpha, channel(rgb[0] + base), channel(rgb[1] + base), channel(rgb[2] + base));
    }

    public static float luminance(int color) {
        return 0.2126f * linear(red(color)) + 0.7152f * linear(green(color)) + 0.0722f * linear(blue(color));
    }

    private static float linear(int channel) {
        float value = channel / 255f;
        return value <= 0.04045f ? value / 12.92f : (float) Math.pow((value + 0.055f) / 1.055f, 2.4);
    }

    /** {@code color} made {@code alpha} (0..255) as opaque as it is. Desktop helper. */
    public static int multiplyAlpha(int color, int alpha) {
        return (color & 0x00FFFFFF) | ((alpha(color) * alpha / 255) << 24);
    }
}
