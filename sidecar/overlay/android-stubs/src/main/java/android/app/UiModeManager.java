package android.app;

@android.annotation.Stub
public class UiModeManager {
    public static final int MODE_NIGHT_AUTO = 0;
    public static final int MODE_NIGHT_NO = 1;
    public static final int MODE_NIGHT_YES = 2;

    /** Matches android.content.res.Configuration.UI_MODE_TYPE_TELEVISION (desktop is TV/landscape). */
    public static final int UI_MODE_TYPE_TELEVISION = 4;

    public int getCurrentModeType() {
        return UI_MODE_TYPE_TELEVISION;
    }

    public int getNightMode() {
        return MODE_NIGHT_YES;
    }
}
