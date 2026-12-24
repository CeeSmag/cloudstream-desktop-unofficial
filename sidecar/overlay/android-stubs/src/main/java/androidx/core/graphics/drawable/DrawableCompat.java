package androidx.core.graphics.drawable;

import android.content.res.ColorStateList;
import android.graphics.PorterDuff;
import android.graphics.drawable.Drawable;

/** AndroidX's names for what drawables do themselves. */
@android.annotation.Implemented
public final class DrawableCompat {
    private DrawableCompat() {}

    public static Drawable wrap(Drawable drawable) { return drawable; }
    public static Drawable unwrap(Drawable drawable) { return drawable; }
    public static void setTint(Drawable drawable, int tint) { drawable.setTint(tint); }
    public static void setTintList(Drawable drawable, ColorStateList tint) { drawable.setTintList(tint); }
    public static void setTintMode(Drawable drawable, PorterDuff.Mode tintMode) { drawable.setTintMode(tintMode); }
}
