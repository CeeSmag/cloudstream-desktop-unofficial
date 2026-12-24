package androidx.core.content;

import android.content.Context;
import android.content.Intent;
import android.content.res.ColorStateList;
import android.graphics.drawable.Drawable;
import android.os.Bundle;
import java.util.concurrent.Executor;

/** AndroidX's names for what a context does itself. */
@android.annotation.Implemented
public class ContextCompat {
    protected ContextCompat() {}

    public static int getColor(Context context, int id) { return context.getColor(id); }
    public static ColorStateList getColorStateList(Context context, int id) { return context.getColorStateList(id); }
    public static Drawable getDrawable(Context context, int id) { return context.getDrawable(id); }
    public static String getString(Context context, int resId) { return context.getString(resId); }
    public static void startActivity(Context context, Intent intent, Bundle options) { context.startActivity(intent, options); }
    public static Executor getMainExecutor(Context context) { return context.getMainExecutor(); }
    public static int checkSelfPermission(Context context, String permission) { return context.checkSelfPermission(permission); }
    public static <T> T getSystemService(Context context, Class<T> serviceClass) { return context.getSystemService(serviceClass); }
}
