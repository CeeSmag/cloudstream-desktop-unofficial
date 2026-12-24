package androidx.fragment.app;

import android.app.Dialog;
import android.content.DialogInterface;
import android.os.Bundle;
import android.os.DesktopMainThread;
import android.view.LayoutInflater;
import android.view.View;
import android.view.Window;

/** Overlay of the pinned stub: a fragment whose view is in a dialog of its own, by AndroidX's rules. */
@android.annotation.Implemented
public class DialogFragment extends Fragment
    implements DialogInterface.OnCancelListener, DialogInterface.OnDismissListener {
    public static final int STYLE_NORMAL = 0;
    public static final int STYLE_NO_TITLE = 1;
    public static final int STYLE_NO_FRAME = 2;
    public static final int STYLE_NO_INPUT = 3;

    private volatile Dialog dialog;
    private int style = STYLE_NORMAL;
    private int theme = 0;
    private boolean cancelable = true;
    private boolean showsDialog = true;
    private boolean viewDestroyed = false;
    private boolean dismissed = false;

    public DialogFragment() {}

    public DialogFragment(int contentLayoutId) {
        super(contentLayoutId);
    }

    public void setStyle(int style, int theme) {
        this.style = style;
        if (theme != 0) {
            this.theme = theme;
        }
    }

    public int getTheme() { return theme; }
    public void setShowsDialog(boolean showsDialog) { this.showsDialog = showsDialog; }
    public boolean getShowsDialog() { return showsDialog; }
    public Dialog onCreateDialog(Bundle savedInstanceState) { return new Dialog(getContext(), getTheme()); }

    public void setupDialog(Dialog dialog, int style) {
        if (style == STYLE_NO_TITLE || style == STYLE_NO_FRAME) {
            dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        }
    }

    // ---- show and dismiss ----

    public void show(FragmentManager manager, String tag) {
        dismissed = false;
        FragmentManager in = manager != null ? manager : getParentFragmentManager();
        in.beginTransaction().add(this, tag).commit();
    }

    public int show(FragmentTransaction transaction, String tag) {
        dismissed = false;
        viewDestroyed = false;
        return transaction.add(this, tag).commit();
    }

    public void showNow(FragmentManager manager, String tag) {
        dismissed = false;
        manager.beginTransaction().add(this, tag).commitNow();
    }

    public void dismiss() { DesktopMainThread.runOrWait(() -> dismissInternal(false)); }
    public void dismissAllowingStateLoss() { dismiss(); }
    public void dismissNow() { dismiss(); }

    private void dismissInternal(boolean fromOnDismiss) {
        if (dismissed) {
            return;
        }
        dismissed = true;
        Dialog current = dialog;
        if (current != null) {
            // It would only ask to be dismissed once more.
            current.setOnDismissListener(null);
            current.dismiss();
            if (!fromOnDismiss) {
                onDismiss(current);
            }
        }
        viewDestroyed = true;
        if (isAdded()) {
            getParentFragmentManager().beginTransaction().remove(this).commit();
        }
    }

    @Override
    public void onCancel(DialogInterface dialog) {}

    @Override
    public void onDismiss(DialogInterface dialog) {
        if (!viewDestroyed) {
            DesktopMainThread.runOrWait(() -> dismissInternal(true));
        }
    }

    public void setCancelable(boolean cancelable) {
        this.cancelable = cancelable;
        if (dialog != null) {
            dialog.setCancelable(cancelable);
        }
    }

    public boolean isCancelable() { return cancelable; }
    public Dialog getDialog() { return dialog; }

    public final Dialog requireDialog() {
        Dialog current = dialog;
        if (current == null) {
            throw new IllegalStateException("DialogFragment " + this + " does not have a Dialog.");
        }
        return current;
    }

    // ---- its life ----

    @Override
    public LayoutInflater onGetLayoutInflater(Bundle savedInstanceState) {
        LayoutInflater inflater = super.onGetLayoutInflater(savedInstanceState);
        if (!showsDialog) {
            return inflater;
        }
        viewDestroyed = false;
        Dialog made = onCreateDialog(savedInstanceState);
        dialog = made;
        if (made == null) {
            showsDialog = false;
            return inflater;
        }
        setupDialog(made, style);
        made.setCancelable(cancelable);
        made.setOnCancelListener(this::onCancel);
        made.setOnDismissListener(this::onDismiss);
        return inflater.cloneInContext(made.getContext());
    }

    @Override
    void placeView() {
        View view = getView();
        if (!showsDialog || dialog == null || view == null) {
            return;
        }
        if (view.getParent() != null) {
            throw new IllegalStateException("DialogFragment can not be attached to a container view");
        }
        dialog.setContentView(view);
    }

    @Override
    public void onStart() {
        super.onStart();
        if (dialog != null) {
            viewDestroyed = false;
            dialog.show();
        }
    }

    @Override
    public void onStop() {
        super.onStop();
        if (dialog != null) {
            dialog.hide();
        }
    }

    @Override
    public void onDestroyView() {
        super.onDestroyView();
        Dialog current = dialog;
        if (current != null) {
            viewDestroyed = true;
            current.setOnDismissListener(null);
            current.dismiss();
            if (!dismissed) {
                onDismiss(current);
            }
            dialog = null;
        }
    }
}
