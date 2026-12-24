package androidx.core.view;

import android.content.res.ColorStateList;
import android.graphics.drawable.Drawable;
import android.view.View;

/** AndroidX's names for what views do themselves. */
@android.annotation.Implemented
public class ViewCompat {
    protected ViewCompat() {}

    public static void setOnApplyWindowInsetsListener(View v, OnApplyWindowInsetsListener listener) {
        v.setOnApplyWindowInsetsListener(listener == null ? null : (view, insets) -> {
            listener.onApplyWindowInsets(view, WindowInsetsCompat.CONSUMED);
            return insets;
        });
    }

    public static WindowInsetsCompat getRootWindowInsets(View view) { return WindowInsetsCompat.CONSUMED; }
    public static void requestApplyInsets(View view) { view.requestApplyInsets(); }
    public static WindowInsetsCompat onApplyWindowInsets(View view, WindowInsetsCompat insets) { return insets; }
    public static void setElevation(View view, float elevation) { view.setElevation(elevation); }
    public static float getElevation(View view) { return view.getElevation(); }
    public static void setBackground(View view, Drawable background) { view.setBackground(background); }
    public static void setBackgroundTintList(View view, ColorStateList tintList) { view.setBackgroundTintList(tintList); }
    public static ColorStateList getBackgroundTintList(View view) { return view.getBackgroundTintList(); }
    public static void setPaddingRelative(View view, int start, int top, int end, int bottom) { view.setPadding(start, top, end, bottom); }
    public static int getPaddingStart(View view) { return view.getPaddingLeft(); }
    public static int getPaddingEnd(View view) { return view.getPaddingRight(); }
    public static boolean isAttachedToWindow(View view) { return view.isAttachedToWindow(); }
    public static boolean isLaidOut(View view) { return view.isLaidOut(); }
    public static int generateViewId() { return View.generateViewId(); }
    public static void setNestedScrollingEnabled(View view, boolean enabled) {}
    public static void setTransitionName(View view, String transitionName) {}
    public static void setImportantForAccessibility(View view, int mode) {}
    public static void postOnAnimation(View view, Runnable action) { view.postOnAnimation(action); }
    public static View requireViewById(View view, int id) { return view.requireViewById(id); }
}
