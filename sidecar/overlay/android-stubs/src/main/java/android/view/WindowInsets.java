package android.view;

import android.graphics.Insets;

/** The room system bars and an on-screen keyboard take: none, on the desktop. */
@android.annotation.Implemented
public final class WindowInsets {
    public static final WindowInsets CONSUMED = new WindowInsets();

    public static final class Type {
        private Type() {}

        public static int statusBars() { return 1; }
        public static int navigationBars() { return 1 << 1; }
        public static int captionBar() { return 1 << 2; }
        public static int ime() { return 1 << 3; }
        public static int displayCutout() { return 1 << 7; }
        public static int systemBars() { return statusBars() | navigationBars() | captionBar(); }
    }

    private WindowInsets() {}

    public Insets getInsets(int typeMask) { return Insets.NONE; }
    public Insets getInsetsIgnoringVisibility(int typeMask) { return Insets.NONE; }
    public boolean isVisible(int typeMask) { return false; }
    public int getSystemWindowInsetLeft() { return 0; }
    public int getSystemWindowInsetTop() { return 0; }
    public int getSystemWindowInsetRight() { return 0; }
    public int getSystemWindowInsetBottom() { return 0; }
    public boolean hasInsets() { return false; }
    public boolean isConsumed() { return true; }
    public WindowInsets consumeSystemWindowInsets() { return this; }
}
