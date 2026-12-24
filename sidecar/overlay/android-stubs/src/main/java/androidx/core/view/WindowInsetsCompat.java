package androidx.core.view;

import androidx.core.graphics.Insets;

/** AndroidX's window insets: no system bars and no on-screen keyboard on the desktop. */
@android.annotation.Implemented
public class WindowInsetsCompat {
    public static final WindowInsetsCompat CONSUMED = new WindowInsetsCompat();

    public static final class Type {
        private Type() {}

        public static int statusBars() { return android.view.WindowInsets.Type.statusBars(); }
        public static int navigationBars() { return android.view.WindowInsets.Type.navigationBars(); }
        public static int captionBar() { return android.view.WindowInsets.Type.captionBar(); }
        public static int ime() { return android.view.WindowInsets.Type.ime(); }
        public static int displayCutout() { return android.view.WindowInsets.Type.displayCutout(); }
        public static int systemBars() { return android.view.WindowInsets.Type.systemBars(); }
    }

    public static WindowInsetsCompat toWindowInsetsCompat(android.view.WindowInsets insets) { return CONSUMED; }
    public Insets getInsets(int typeMask) { return Insets.NONE; }
    public Insets getInsetsIgnoringVisibility(int typeMask) { return Insets.NONE; }
    public boolean isVisible(int typeMask) { return false; }
    public boolean isConsumed() { return true; }
    public Insets getSystemWindowInsets() { return Insets.NONE; }
    public int getSystemWindowInsetBottom() { return 0; }
    public int getSystemWindowInsetTop() { return 0; }
    public android.view.WindowInsets toWindowInsets() { return android.view.WindowInsets.CONSUMED; }
}
