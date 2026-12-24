package android.app;

import android.content.Context;
import android.content.DialogInterface;
import android.content.res.DesktopTheme;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.os.Bundle;
import android.os.DesktopMainThread;
import android.view.DesktopWindowOwner;
import android.view.KeyEvent;
import android.view.LayoutInflater;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.widget.LinearLayout;
import android.widget.TextView;
import com.lagradost.cloudstream3.desktop.shadowui.ShadowDialog;
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi;

/**
 * Overlay of the pinned {@code Dialog} stub: a real window with real views, opened and closed in the
 * order AOSP's does it (Apache License 2.0).
 */
@android.annotation.Implemented
public class Dialog implements DialogInterface, DesktopWindowOwner {
    private final Context context;
    private final Window window;
    private DialogInterface.OnShowListener showListener;
    private DialogInterface.OnDismissListener dismissListener;
    private DialogInterface.OnCancelListener cancelListener;
    private DialogInterface.OnKeyListener keyListener;
    private CharSequence title;
    private boolean cancelable = true;
    private boolean canceled = false;
    private boolean created = false;
    private volatile boolean showing = false;

    public Dialog(Context context) {
        this(context, 0);
    }

    public Dialog(Context context, int themeResId) {
        this.context = context != null ? context : android.content.DesktopContextProvider.INSTANCE.getContext();
        window = new Window(this.context);
        window.setCloseOnTouchOutside(true);
        applyTheme(themeResId);
    }

    protected Dialog(Context context, boolean cancelable, DialogInterface.OnCancelListener cancelListener) {
        this(context);
        this.cancelable = cancelable;
        this.cancelListener = cancelListener;
    }

    /** A few themes of Android fill the screen; every other one is the app's dialog. */
    private void applyTheme(int theme) {
        switch (theme) {
            case android.R.style.Theme_Black_NoTitleBar_Fullscreen:
            case android.R.style.Theme_Black_NoTitleBar:
            case android.R.style.Theme_DeviceDefault_NoActionBar_Fullscreen:
            case android.R.style.Theme_NoTitleBar_Fullscreen:
                window.setFloating(false);
                window.setBackgroundDrawable(new ColorDrawable(Color.BLACK));
                break;
            case android.R.style.Theme_Translucent_NoTitleBar:
            case android.R.style.Theme_Translucent_NoTitleBar_Fullscreen:
                window.setFloating(false);
                window.clearLook();
                break;
            default:
                window.setFloating(true);
                window.setBackgroundDrawable(DesktopTheme.dialogBackground(density()));
        }
    }

    protected final float density() { return context.getResources().getDisplayMetrics().density; }
    public final Context getContext() { return context; }
    @Override public Window getWindow() { return window; }
    public LayoutInflater getLayoutInflater() { return LayoutInflater.from(context); }
    public final Activity getOwnerActivity() { return context instanceof Activity ? (Activity) context : null; }
    public final void setOwnerActivity(Activity activity) {}
    public boolean isShowing() { return showing; }
    public final boolean requestWindowFeature(int featureId) { return window.requestFeature(featureId); }
    public View getCurrentFocus() { return window.getCurrentFocus(); }

    // ---- content ----

    public void setTitle(CharSequence title) { this.title = title; }
    public void setTitle(int titleId) { setTitle(context.getText(titleId)); }
    protected final CharSequence title() { return title; }

    public void setContentView(View view) { setContentView(view, null); }

    public void setContentView(View view, ViewGroup.LayoutParams params) {
        window.setContentView(view, params);
        addTitle();
    }

    public void setContentView(int layoutResID) {
        window.setContentView(layoutResID);
        addTitle();
    }

    public void addContentView(View view, ViewGroup.LayoutParams params) { window.addContentView(view, params); }

    /** A dialog with a title and content of its own shows the title above it. */
    private void addTitle() {
        ViewGroup parent = window.getContentParent();
        if (title == null || title.length() == 0 || window.hasFeature(Window.FEATURE_NO_TITLE) || parent.getChildCount() != 1) {
            return;
        }
        View content = parent.getChildAt(0);
        ViewGroup.LayoutParams params = content.getLayoutParams();
        parent.removeAllViews();
        float dp = density();
        TextView heading = new TextView(context);
        heading.setText(title);
        heading.setTextSize(20f);
        heading.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        heading.setSingleLine(true);
        heading.setPadding(Math.round(24 * dp), Math.round(18 * dp), Math.round(24 * dp), Math.round(8 * dp));
        LinearLayout column = new LinearLayout(context);
        column.setOrientation(LinearLayout.VERTICAL);
        column.addView(heading, new LinearLayout.LayoutParams(-1, -2));
        column.addView(content, new LinearLayout.LayoutParams(params.width, params.height));
        parent.addView(column);
    }

    public <T extends View> T findViewById(int id) { return window.findViewById(id); }

    // ---- open and close ----

    protected void onCreate(Bundle savedInstanceState) {}
    protected void onStart() {}
    protected void onStop() {}
    public void onAttachedToWindow() {}
    public void onDetachedFromWindow() {}
    public void onContentChanged() {}
    public void onWindowFocusChanged(boolean hasFocus) {}

    public void create() {
        if (!created) {
            created = true;
            onCreate(null);
        }
    }

    public void show() { DesktopMainThread.runOrWait(this::open); }

    private void open() {
        if (showing) {
            return;
        }
        canceled = false;
        create();
        onStart();
        if (window.getContentParent().getChildCount() == 0) {
            addTitle();
        }
        showing = true;
        ShadowUi.INSTANCE.push(new ShadowDialog(this));
        onAttachedToWindow();
        DialogInterface.OnShowListener listener = showListener;
        if (listener != null) {
            DesktopMainThread.later(() -> listener.onShow(this));
        }
    }

    public void hide() {
        DesktopMainThread.runOrWait(() -> {
            showing = false;
            ShadowUi.INSTANCE.pop(this);
        });
    }

    @Override
    public void dismiss() { DesktopMainThread.runOrWait(this::close); }

    private void close() {
        if (!showing) {
            return;
        }
        showing = false;
        ShadowUi.INSTANCE.pop(this);
        onDetachedFromWindow();
        onStop();
        DialogInterface.OnDismissListener listener = dismissListener;
        if (listener != null) {
            DesktopMainThread.later(() -> listener.onDismiss(this));
        }
    }

    @Override
    public void cancel() {
        DesktopMainThread.runOrWait(() -> {
            DialogInterface.OnCancelListener listener = cancelListener;
            if (!canceled && listener != null) {
                canceled = true;
                DesktopMainThread.later(() -> listener.onCancel(this));
            }
            dismiss();
        });
    }

    public void setCancelable(boolean flag) { cancelable = flag; }
    protected final boolean isCancelable() { return cancelable; }

    public void setCanceledOnTouchOutside(boolean cancel) {
        if (cancel) {
            cancelable = true;
        }
        window.setCloseOnTouchOutside(cancel);
    }

    public void setOnShowListener(DialogInterface.OnShowListener listener) { showListener = listener; }
    public void setOnDismissListener(DialogInterface.OnDismissListener listener) { dismissListener = listener; }
    public void setOnCancelListener(DialogInterface.OnCancelListener listener) { cancelListener = listener; }
    public void setOnKeyListener(DialogInterface.OnKeyListener onKeyListener) { keyListener = onKeyListener; }

    // ---- touch and keys ----

    public void onBackPressed() {
        if (cancelable) {
            cancel();
        }
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent ev) {
        return window.getDecorView().dispatchTouchEvent(ev) || onTouchEvent(ev);
    }

    public boolean onTouchEvent(MotionEvent event) {
        if (cancelable && showing && window.shouldCloseOnTouch(event)) {
            cancel();
            return true;
        }
        return false;
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (keyListener != null && keyListener.onKey(this, event.getKeyCode(), event)) {
            return true;
        }
        if (window.getDecorView().dispatchKeyEvent(event)) {
            return true;
        }
        return event.getAction() == KeyEvent.ACTION_DOWN ? onKeyDown(event.getKeyCode(), event) : onKeyUp(event.getKeyCode(), event);
    }

    public boolean onKeyDown(int keyCode, KeyEvent event) { return keyCode == KeyEvent.KEYCODE_BACK; }

    public boolean onKeyUp(int keyCode, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            onBackPressed();
            return true;
        }
        return false;
    }
}
