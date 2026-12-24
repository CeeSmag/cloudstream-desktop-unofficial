package android.view;

/** Overlay of the pinned stub: a key going down or up, with Android's numbers for the keys. */
@android.annotation.Implemented
public class KeyEvent {
    public static final int ACTION_DOWN = 0;
    public static final int ACTION_UP = 1;
    public static final int KEYCODE_UNKNOWN = 0;
    public static final int KEYCODE_HOME = 3;
    public static final int KEYCODE_BACK = 4;
    public static final int KEYCODE_DPAD_UP = 19;
    public static final int KEYCODE_DPAD_DOWN = 20;
    public static final int KEYCODE_DPAD_LEFT = 21;
    public static final int KEYCODE_DPAD_RIGHT = 22;
    public static final int KEYCODE_0 = 7;
    public static final int KEYCODE_9 = 16;
    public static final int KEYCODE_DPAD_CENTER = 23;
    public static final int KEYCODE_A = 29;
    public static final int KEYCODE_C = 31;
    public static final int KEYCODE_V = 50;
    public static final int KEYCODE_X = 52;
    public static final int KEYCODE_Z = 54;
    public static final int KEYCODE_TAB = 61;
    public static final int KEYCODE_SPACE = 62;
    public static final int KEYCODE_ENTER = 66;
    public static final int KEYCODE_DEL = 67;
    public static final int KEYCODE_MENU = 82;
    public static final int KEYCODE_PAGE_UP = 92;
    public static final int KEYCODE_PAGE_DOWN = 93;
    public static final int KEYCODE_ESCAPE = 111;
    public static final int KEYCODE_FORWARD_DEL = 112;
    public static final int KEYCODE_MOVE_HOME = 122;
    public static final int KEYCODE_MOVE_END = 123;
    public static final int KEYCODE_NUMPAD_ENTER = 160;
    public static final int META_ALT_ON = 0x02;
    public static final int META_SHIFT_ON = 0x01;
    public static final int META_CTRL_ON = 0x1000;

    private final int action;
    private final int code;
    private final int repeat;
    private final int metaState;
    private final long time = android.os.SystemClock.uptimeMillis();

    public KeyEvent(int action, int code) {
        this(0L, 0L, action, code, 0, 0);
    }

    public KeyEvent(long downTime, long eventTime, int action, int code, int repeat) {
        this(downTime, eventTime, action, code, repeat, 0);
    }

    public KeyEvent(long downTime, long eventTime, int action, int code, int repeat, int metaState) {
        this.action = action;
        this.code = code;
        this.repeat = repeat;
        this.metaState = metaState;
    }

    public final int getAction() { return action; }
    public final int getKeyCode() { return code; }
    public final int getRepeatCount() { return repeat; }
    public final int getMetaState() { return metaState; }
    public final long getEventTime() { return time; }
    public final long getDownTime() { return time; }
    public final boolean isShiftPressed() { return (metaState & META_SHIFT_ON) != 0; }
    public final boolean isCtrlPressed() { return (metaState & META_CTRL_ON) != 0; }
    public final boolean isAltPressed() { return (metaState & META_ALT_ON) != 0; }
    public final boolean isMetaPressed() { return false; }

    /** The letter or digit of the key; 0 for a key that types nothing. */
    public final int getUnicodeChar() {
        if (code >= KEYCODE_0 && code <= KEYCODE_9) {
            return '0' + code - KEYCODE_0;
        }
        if (code >= KEYCODE_A && code <= KEYCODE_Z) {
            return (isShiftPressed() ? 'A' : 'a') + code - KEYCODE_A;
        }
        return code == KEYCODE_SPACE ? ' ' : 0;
    }

    public final boolean isLongPress() { return false; }
    public final boolean isCanceled() { return false; }
    public final boolean isTracking() { return true; }
    public final void startTracking() {}
}
