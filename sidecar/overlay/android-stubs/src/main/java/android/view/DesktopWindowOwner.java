package android.view;

/** What has a window on the screen: a dialog or an activity. Desktop only. */
public interface DesktopWindowOwner {
    Window getWindow();

    boolean dispatchTouchEvent(MotionEvent ev);

    boolean dispatchKeyEvent(KeyEvent event);
}
