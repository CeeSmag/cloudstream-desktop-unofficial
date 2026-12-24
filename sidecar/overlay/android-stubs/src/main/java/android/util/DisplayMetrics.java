package android.util;

/**
 * Overlay of the pinned stub: the size of the screen a plugin lays itself out for. The settings host
 * sets it to the window's before it opens a plugin ({@link #setDesktop}); every {@code Resources}
 * shares the one object, as an activity's do on Android.
 */
@android.annotation.Implemented
public class DisplayMetrics {
    public static final int DENSITY_DEFAULT = 160;

    private static final DisplayMetrics DESKTOP = new DisplayMetrics();

    public volatile float density = 2.0f;
    public volatile int widthPixels = 1080;
    public volatile int heightPixels = 1920;
    public volatile int densityDpi = 320;
    public volatile float scaledDensity = 2.0f;
    public volatile float xdpi = 320.0f;
    public volatile float ydpi = 320.0f;

    public static DisplayMetrics desktop() { return DESKTOP; }

    /** The host's screen from now on. Desktop only. */
    public static void setDesktop(int widthPixels, int heightPixels, float density) {
        DESKTOP.widthPixels = widthPixels;
        DESKTOP.heightPixels = heightPixels;
        DESKTOP.density = density;
        DESKTOP.scaledDensity = density;
        DESKTOP.densityDpi = Math.round(density * DENSITY_DEFAULT);
        DESKTOP.xdpi = DESKTOP.densityDpi;
        DESKTOP.ydpi = DESKTOP.densityDpi;
    }

    public void setTo(DisplayMetrics other) {
        density = other.density;
        widthPixels = other.widthPixels;
        heightPixels = other.heightPixels;
        densityDpi = other.densityDpi;
        scaledDensity = other.scaledDensity;
        xdpi = other.xdpi;
        ydpi = other.ydpi;
    }
}
