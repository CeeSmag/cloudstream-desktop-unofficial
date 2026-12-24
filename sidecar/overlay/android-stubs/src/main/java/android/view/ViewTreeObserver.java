package android.view;

import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

/** Overlay of the pinned stub: tells listeners after a window was really laid out. */
@android.annotation.Implemented
public class ViewTreeObserver {
    public interface OnGlobalLayoutListener {
        void onGlobalLayout();
    }

    public interface OnPreDrawListener {
        boolean onPreDraw();
    }

    public interface OnGlobalFocusChangeListener {
        void onGlobalFocusChanged(View oldFocus, View newFocus);
    }

    public interface OnScrollChangedListener {
        void onScrollChanged();
    }

    private final List<OnGlobalLayoutListener> layoutListeners = new CopyOnWriteArrayList<>();
    private final List<OnPreDrawListener> drawListeners = new CopyOnWriteArrayList<>();
    private final List<OnGlobalFocusChangeListener> focusListeners = new CopyOnWriteArrayList<>();

    public void addOnGlobalLayoutListener(OnGlobalLayoutListener listener) {
        if (listener != null) {
            layoutListeners.add(listener);
        }
    }

    public void removeOnGlobalLayoutListener(OnGlobalLayoutListener victim) { layoutListeners.remove(victim); }
    public void removeGlobalOnLayoutListener(OnGlobalLayoutListener victim) { layoutListeners.remove(victim); }

    public void addOnPreDrawListener(OnPreDrawListener listener) {
        if (listener != null) {
            drawListeners.add(listener);
        }
    }

    public void removeOnPreDrawListener(OnPreDrawListener victim) { drawListeners.remove(victim); }

    public void addOnGlobalFocusChangeListener(OnGlobalFocusChangeListener listener) {
        if (listener != null) {
            focusListeners.add(listener);
        }
    }

    public void removeOnGlobalFocusChangeListener(OnGlobalFocusChangeListener victim) { focusListeners.remove(victim); }
    public void addOnScrollChangedListener(OnScrollChangedListener listener) {}
    public void removeOnScrollChangedListener(OnScrollChangedListener listener) {}
    public boolean isAlive() { return true; }

    /** Desktop: the host laid the window out. A listener that takes itself away gets no second call. */
    public void dispatchOnGlobalLayout() {
        for (OnGlobalLayoutListener listener : layoutListeners) {
            listener.onGlobalLayout();
        }
        for (OnPreDrawListener listener : drawListeners) {
            listener.onPreDraw();
        }
    }

    void dispatchFocusChange(View oldFocus, View newFocus) {
        for (OnGlobalFocusChangeListener listener : focusListeners) {
            listener.onGlobalFocusChanged(oldFocus, newFocus);
        }
    }
}
