package android.view;

import android.content.Context;
import android.content.ContextWrapper;
import android.content.res.Resources;

/** A context with a theme of its own; every theme looks like the app's here. */
@android.annotation.Implemented
public class ContextThemeWrapper extends ContextWrapper {
    public ContextThemeWrapper() {}

    public ContextThemeWrapper(Context base, int themeResId) {
        super(base);
    }

    public ContextThemeWrapper(Context base, Resources.Theme theme) {
        super(base);
    }
}
