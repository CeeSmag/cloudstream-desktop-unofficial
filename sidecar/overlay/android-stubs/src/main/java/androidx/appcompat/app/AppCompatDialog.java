package androidx.appcompat.app;

import android.app.Dialog;
import android.content.Context;
import android.content.DialogInterface;

/** AppCompat's plain dialog, the base of its others. */
@android.annotation.Implemented
public class AppCompatDialog extends Dialog {
    public AppCompatDialog(Context context) {
        super(context);
    }

    public AppCompatDialog(Context context, int theme) {
        super(context, theme);
    }

    protected AppCompatDialog(Context context, boolean cancelable, DialogInterface.OnCancelListener cancelListener) {
        super(context, cancelable, cancelListener);
    }

    public boolean supportRequestWindowFeature(int featureId) { return requestWindowFeature(featureId); }
    public void invalidateOptionsMenu() {}
}
