package android.view;

import android.graphics.drawable.Drawable;

/**
 * A dialog's or activity's window. There is no window on the desktop, so every call only keeps
 * what it is given.
 *
 * <p>Replaces the pinned stub to add Android's {@code setAttributes(WindowManager.LayoutParams)}
 * and {@code getAttributes()}: plugins compiled against Android link to that exact signature
 * (ArabicSiteB's player dialog did, and failed with {@code NoSuchMethodError} on the old
 * {@code setAttributes(Object)}). The pinned members are kept unchanged so nothing that links to
 * them breaks.
 */
@android.annotation.Stub
public class Window {
    /** The window's layout, as Android keeps it; read and written by the plugin's own thread. */
    private volatile WindowManager.LayoutParams attributes = new WindowManager.LayoutParams();

    public void setBackgroundDrawable(Drawable drawable) {}
    public void setDimAmount(float amount) {}

    /** Kept from the pinned stub, unchanged (not an Android signature). */
    public void setAttributes(Object attrs) {}

    /** Android: changes the window's layout. Nothing is drawn; the params are kept. */
    public void setAttributes(WindowManager.LayoutParams attrs) {
        if (attrs != null) {
            attributes = attrs;
        }
    }

    /** Android: the window's current layout, never null. */
    public WindowManager.LayoutParams getAttributes() {
        return attributes;
    }
}
