package android.view;

/** Overlay of the pinned stub: also keeps what a window asks for (dimming, soft keyboard, margins). */
@android.annotation.Implemented
public interface WindowManager extends ViewManager {
    Display getDefaultDisplay();

    class LayoutParams extends ViewGroup.LayoutParams {
        public static final int FLAG_DIM_BEHIND = 0x00000002;
        public static final int FLAG_NOT_FOCUSABLE = 0x00000008;
        public static final int FLAG_NOT_TOUCHABLE = 0x00000010;
        public static final int FLAG_NOT_TOUCH_MODAL = 0x00000020;
        public static final int FLAG_KEEP_SCREEN_ON = 0x00000080;
        public static final int FLAG_LAYOUT_IN_SCREEN = 0x00000100;
        public static final int FLAG_LAYOUT_NO_LIMITS = 0x00000200;
        public static final int FLAG_FULLSCREEN = 0x00000400;
        public static final int FLAG_SECURE = 0x00002000;
        public static final int FLAG_WATCH_OUTSIDE_TOUCH = 0x00040000;
        public static final int FLAG_HARDWARE_ACCELERATED = 0x01000000;
        public static final int FLAG_TRANSLUCENT_STATUS = 0x04000000;
        public static final int FLAG_TRANSLUCENT_NAVIGATION = 0x08000000;
        public static final int FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS = 0x80000000;
        public static final int SOFT_INPUT_STATE_UNSPECIFIED = 0;
        public static final int SOFT_INPUT_STATE_HIDDEN = 2;
        public static final int SOFT_INPUT_STATE_ALWAYS_HIDDEN = 3;
        public static final int SOFT_INPUT_STATE_VISIBLE = 4;
        public static final int SOFT_INPUT_STATE_ALWAYS_VISIBLE = 5;
        public static final int SOFT_INPUT_ADJUST_RESIZE = 0x10;
        public static final int SOFT_INPUT_ADJUST_PAN = 0x20;
        public static final int SOFT_INPUT_ADJUST_NOTHING = 0x30;
        public static final int TYPE_APPLICATION = 2;
        public static final int TYPE_APPLICATION_PANEL = 1000;
        public static final int LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES = 1;

        public int x;
        public int y;
        public float horizontalWeight;
        public float verticalWeight;
        public float horizontalMargin;
        public float verticalMargin;
        public float alpha = 1.0f;
        public float dimAmount = 1.0f;
        public float screenBrightness = -1f;
        public int flags;
        public int softInputMode;
        public int gravity;
        public int type = TYPE_APPLICATION;
        public int format;
        public int windowAnimations;
        public int screenOrientation = -1;
        public int layoutInDisplayCutoutMode;
        public String packageName;

        public LayoutParams() {
            super(MATCH_PARENT, MATCH_PARENT);
        }

        public LayoutParams(int type) {
            this();
            this.type = type;
        }

        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(int width, int height, int type, int flags, int format) {
            super(width, height);
            this.type = type;
            this.flags = flags;
            this.format = format;
        }

        public LayoutParams(int width, int height, int x, int y, int type, int flags, int format) {
            this(width, height, type, flags, format);
            this.x = x;
            this.y = y;
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source != null ? source.width : WRAP_CONTENT, source != null ? source.height : WRAP_CONTENT);
        }

        /** Takes everything over from another window's layout. */
        public final int copyFrom(LayoutParams o) {
            width = o.width;
            height = o.height;
            x = o.x;
            y = o.y;
            horizontalMargin = o.horizontalMargin;
            verticalMargin = o.verticalMargin;
            alpha = o.alpha;
            dimAmount = o.dimAmount;
            flags = o.flags;
            softInputMode = o.softInputMode;
            gravity = o.gravity;
            type = o.type;
            format = o.format;
            windowAnimations = o.windowAnimations;
            return -1;
        }
    }
}
