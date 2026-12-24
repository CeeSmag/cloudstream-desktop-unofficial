package android.app;

@android.annotation.Stub
public class UiModeManager {
    public static final int MODE_NIGHT_AUTO = 0;
    public static final int MODE_NIGHT_NO = 1;
    public static final int MODE_NIGHT_YES = 2;

    /** The same as in {@code android.content.res.Configuration}. */
    public static final int UI_MODE_TYPE_NORMAL = 1;
    public static final int UI_MODE_TYPE_TELEVISION = 4;

    /** Plugins show their settings as on a phone: with a pointer, not with a television's remote. */
    public int getCurrentModeType() {
        return UI_MODE_TYPE_NORMAL;
    }

    public int getNightMode() {
        return MODE_NIGHT_YES;
    }
}
