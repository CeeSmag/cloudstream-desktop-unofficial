package androidx.core.content.res;

import android.content.res.ColorStateList;
import android.content.res.Resources;
import android.graphics.drawable.Drawable;

/** AndroidX's names for what resources do themselves. */
@android.annotation.Implemented
public final class ResourcesCompat {
    public static final int ID_NULL = 0;

    private ResourcesCompat() {}

    public static Drawable getDrawable(Resources res, int id, Resources.Theme theme) { return res.getDrawable(id, theme); }
    public static int getColor(Resources res, int id, Resources.Theme theme) { return res.getColor(id, theme); }
    public static ColorStateList getColorStateList(Resources res, int id, Resources.Theme theme) { return res.getColorStateList(id, theme); }
}
