package android.view.inputmethod;

import android.os.IBinder;
import android.view.View;

/** Android's on-screen keyboard; the desktop has a real one, so there is nothing to show or hide. */
@android.annotation.Implemented
public class InputMethodManager {
    public static final int SHOW_IMPLICIT = 1;
    public static final int SHOW_FORCED = 2;
    public static final int HIDE_IMPLICIT_ONLY = 1;
    public static final int HIDE_NOT_ALWAYS = 2;

    public boolean showSoftInput(View view, int flags) { return view != null && view.requestFocus(); }
    public boolean hideSoftInputFromWindow(IBinder windowToken, int flags) { return false; }
    public void toggleSoftInput(int showFlags, int hideFlags) {}
    public boolean isActive() { return false; }
    public boolean isActive(View view) { return view != null && view.isFocused(); }
    public boolean isAcceptingText() { return false; }
    public void restartInput(View view) {}
}
