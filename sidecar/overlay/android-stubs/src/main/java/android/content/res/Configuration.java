package android.content.res;

import java.util.Locale;

/** The desktop as Android would describe it: an English phone held upright, in dark mode. */
@android.annotation.Implemented
public class Configuration {
    public static final int ORIENTATION_UNDEFINED = 0;
    public static final int ORIENTATION_PORTRAIT = 1;
    public static final int ORIENTATION_LANDSCAPE = 2;
    public static final int UI_MODE_TYPE_MASK = 0x0F;
    public static final int UI_MODE_TYPE_NORMAL = 1;
    public static final int UI_MODE_TYPE_TELEVISION = 4;
    public static final int UI_MODE_NIGHT_MASK = 0x30;
    public static final int UI_MODE_NIGHT_NO = 0x10;
    public static final int UI_MODE_NIGHT_YES = 0x20;
    public static final int SCREENLAYOUT_SIZE_MASK = 0x0F;
    public static final int SCREENLAYOUT_SIZE_NORMAL = 2;

    public float fontScale = 1f;
    public Locale locale = Locale.ENGLISH;
    public int orientation = ORIENTATION_PORTRAIT;
    public int uiMode = UI_MODE_TYPE_NORMAL | UI_MODE_NIGHT_YES;
    public int screenLayout = SCREENLAYOUT_SIZE_NORMAL;
    public int screenWidthDp = 411;
    public int screenHeightDp = 868;
    public int smallestScreenWidthDp = 411;
    public int densityDpi = 160;

    public Configuration() {}

    public Configuration(Configuration other) {
        setTo(other);
    }

    public void setTo(Configuration other) {
        if (other == null) {
            return;
        }
        fontScale = other.fontScale;
        locale = other.locale;
        orientation = other.orientation;
        uiMode = other.uiMode;
        screenLayout = other.screenLayout;
        screenWidthDp = other.screenWidthDp;
        screenHeightDp = other.screenHeightDp;
        smallestScreenWidthDp = other.smallestScreenWidthDp;
        densityDpi = other.densityDpi;
    }

    public boolean isNightModeActive() { return (uiMode & UI_MODE_NIGHT_MASK) == UI_MODE_NIGHT_YES; }
    public int getLayoutDirection() { return 0; }
}
