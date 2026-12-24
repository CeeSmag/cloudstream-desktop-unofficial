package android.app;

import android.content.Context;
import android.content.Intent;
import android.os.Bundle;
import android.os.DesktopMainThread;
import android.view.ContextThemeWrapper;
import android.view.DesktopWindowOwner;
import android.view.KeyEvent;
import android.view.LayoutInflater;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import com.lagradost.cloudstream3.desktop.shadowui.ShadowDialog;
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi;
import java.io.File;

/**
 * Overlay of the pinned stub: the screen the plugin's settings open over. It is a wrapped context, as
 * on Android, and is itself shown only when a plugin puts something into it.
 */
@android.annotation.Implemented
public class Activity extends ContextThemeWrapper implements DesktopWindowOwner {
    public static final int RESULT_CANCELED = 0;
    public static final int RESULT_OK = -1;

    /** Made when first asked for: most activities here never show anything. */
    private Window window;
    private boolean finishing = false;

    public Activity() {
        this(null);
    }

    public Activity(File baseDir) {
        super(new Context(baseDir), 0);
    }

    @Override
    public synchronized Window getWindow() {
        if (window == null) {
            window = new Window(this);
            window.getContentParent().setOnHierarchyChange(this::onContentChanged);
        }
        return window;
    }

    /** Joins the stack of windows with the first view it holds and leaves it with the last. */
    private void onContentChanged() {
        boolean holds = window.getContentParent().getChildCount() > 0;
        if (holds && !ShadowUi.INSTANCE.isShowing(this)) {
            ShadowUi.INSTANCE.pushLowest(new ShadowDialog(this));
        } else if (!holds) {
            ShadowUi.INSTANCE.pop(this);
        }
    }

    public WindowManager getWindowManager() { return (WindowManager) getSystemService(Context.WINDOW_SERVICE); }
    public final Application getApplication() { return (Application) getApplicationContext(); }
    public LayoutInflater getLayoutInflater() { return LayoutInflater.from(this); }
    public Intent getIntent() { return new Intent(Intent.ACTION_MAIN); }
    public final void runOnUiThread(Runnable action) { DesktopMainThread.runOrPost(action); }
    public void setContentView(View view) { getWindow().setContentView(view); }
    public void setContentView(View view, ViewGroup.LayoutParams params) { getWindow().setContentView(view, params); }
    public void setContentView(int layoutResId) { getWindow().setContentView(layoutResId); }
    public void addContentView(View view, ViewGroup.LayoutParams params) { getWindow().addContentView(view, params); }
    public <T extends View> T findViewById(int id) { return getWindow().findViewById(id); }
    public View getCurrentFocus() { return getWindow().getCurrentFocus(); }
    public void setTitle(CharSequence title) {}
    public void setTitle(int titleId) {}
    public CharSequence getTitle() { return "CloudStream"; }
    public void setRequestedOrientation(int requestedOrientation) {}
    public int getRequestedOrientation() { return -1; }
    public final boolean requestWindowFeature(int featureId) { return getWindow().requestFeature(featureId); }
    public void setResult(int resultCode) {}
    public void startActivityForResult(Intent intent, int requestCode) { startActivity(intent); }
    public void startActivityForResult(Intent intent, int requestCode, Bundle options) { startActivity(intent); }
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {}
    public boolean isFinishing() { return finishing; }
    public boolean isDestroyed() { return false; }
    public boolean isChangingConfigurations() { return false; }

    /** Closing the one activity closes the app on Android; here it closes the plugin's screens. */
    public void finish() { runOnUiThread(ShadowUi.INSTANCE::closeAll); }
    public void finishAffinity() { finish(); }
    public void recreate() { ShadowUi.INSTANCE.requestRestart(); }

    public void onBackPressed() {
        getWindow().getContentParent().removeAllViews();
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent ev) {
        return getWindow().getDecorView().dispatchTouchEvent(ev);
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (getWindow().getDecorView().dispatchKeyEvent(event)) {
            return true;
        }
        if (event.getKeyCode() == KeyEvent.KEYCODE_BACK && event.getAction() == KeyEvent.ACTION_UP) {
            onBackPressed();
            return true;
        }
        return false;
    }
}
