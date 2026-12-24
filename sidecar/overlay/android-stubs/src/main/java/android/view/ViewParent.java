package android.view;

/** Overlay of the pinned stub: what a view may ask of what holds it. */
@android.annotation.Implemented
public interface ViewParent {
    void requestLayout();

    boolean isLayoutRequested();

    default ViewParent getParent() { return null; }

    default void requestDisallowInterceptTouchEvent(boolean disallowIntercept) {}

    default void requestChildFocus(View child, View focused) {}

    default void clearChildFocus(View child) {}

    default void bringChildToFront(View child) {}

    default View focusSearch(View focused, int direction) { return focused != null ? focused.focusSearch(direction) : null; }
}
