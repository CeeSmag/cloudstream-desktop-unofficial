package android.content;

import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.res.Resources;
import java.io.File;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

@android.annotation.Implemented
public class Context {
    public static final int MODE_PRIVATE = 0;
    public static final String WINDOW_SERVICE = "window";
    public static final String UI_MODE_SERVICE = "uimode";
    public static final String CLIPBOARD_SERVICE = "clipboard";
    public static final String LAYOUT_INFLATER_SERVICE = "layout_inflater";
    public static final String INPUT_METHOD_SERVICE = "input_method";
    public static final String ACTIVITY_SERVICE = "activity";
    private static final String[] SERVICES = {ACTIVITY_SERVICE, WINDOW_SERVICE, UI_MODE_SERVICE, CLIPBOARD_SERVICE,
        LAYOUT_INFLATER_SERVICE, INPUT_METHOD_SERVICE};

    /**
     * Optional host hook that intercepts `startActivity(Intent)` URLs during a settings UI session
     * so the trusted desktop host can ask the user before opening any external link.
     */
    public static volatile java.util.function.Consumer<String> externalUrlHandler = null;

    private static final String DEFAULT_PACKAGE_NAME = "com.lagradost.cloudstream3.desktop";

    /** Where this context's files are; {@code null} is the desktop's own folder. Made when first used. */
    private final File baseDir;
    private final Resources resources = new Resources();
    private final PackageManager packageManager = new PackageManager();
    private final ContentResolver contentResolver = new ContentResolver();
    private final android.view.WindowManager windowManager = new android.view.DesktopWindowManager();
    private final Map<String, SharedPreferences> preferences = new ConcurrentHashMap<>();
    private volatile Context application;

    public Context() {
        this(null);
    }

    public Context(File baseDir) {
        this.baseDir = baseDir;
    }

    private File folder(String name) {
        File base = baseDir != null ? baseDir : getDefaultBaseDir();
        File dir = name == null ? base : new File(base, name);
        if (!dir.exists()) {
            dir.mkdirs();
        }
        return dir;
    }

    public final String getString(int resId) {
        return getResources().getString(resId);
    }

    public final String getString(int resId, Object... formatArgs) {
        return getResources().getString(resId, formatArgs);
    }

    /** The app: one for every context that stands on this one. */
    public Context getApplicationContext() {
        Context known = application;
        if (known == null) {
            synchronized (this) {
                known = application;
                if (known == null) {
                    known = new android.app.Application(this);
                    application = known;
                }
            }
        }
        return known;
    }

    public File getFilesDir() { return folder("files"); }
    public File getCacheDir() { return folder("cache"); }
    public File getCodeCacheDir() { return folder("code_cache"); }
    public File getNoBackupFilesDir() { return folder("no_backup"); }
    public File getDataDir() { return folder(null); }
    public File getExternalFilesDir(String type) { return folder(type == null ? "external" : "external/" + type); }
    public File getExternalCacheDir() { return folder("external/cache"); }
    public File getDatabasePath(String name) { return new File(folder("databases"), new File(name).getName()); }
    public File getDir(String name, int mode) { return folder(name); }

    public SharedPreferences getSharedPreferences(String name, int mode) {
        return preferences.computeIfAbsent(name, key -> new DesktopSharedPreferences(name));
    }

    public Resources getResources() {
        return resources;
    }

    /** The context's own assets (none on desktop); a plugin's files are in {@code plugin.resources}. */
    public android.content.res.AssetManager getAssets() {
        return resources.getAssets();
    }

    public PackageManager getPackageManager() {
        return packageManager;
    }

    public ApplicationInfo getApplicationInfo() {
        ApplicationInfo info = new ApplicationInfo();
        info.packageName = getPackageName();
        String base = folder(null).getAbsolutePath();
        info.dataDir = base;
        info.sourceDir = base;
        return info;
    }

    public ContentResolver getContentResolver() {
        return contentResolver;
    }

    public String getPackageName() {
        return DEFAULT_PACKAGE_NAME;
    }

    public Object getSystemService(String name) {
        if ("activity".equals(name)) {
            return new android.app.ActivityManager();
        }
        if (WINDOW_SERVICE.equals(name)) {
            return windowManager;
        }
        if (UI_MODE_SERVICE.equals(name)) {
            return new android.app.UiModeManager();
        }
        if (CLIPBOARD_SERVICE.equals(name)) {
            return new ClipboardManager();
        }
        if (LAYOUT_INFLATER_SERVICE.equals(name)) {
            return android.view.LayoutInflater.from(this);
        }
        if (INPUT_METHOD_SERVICE.equals(name)) {
            return new android.view.inputmethod.InputMethodManager();
        }
        return null;
    }

    @SuppressWarnings("unchecked")
    public final <T> T getSystemService(Class<T> serviceClass) {
        for (String name : SERVICES) {
            Object service = getSystemService(name);
            if (serviceClass.isInstance(service)) {
                return (T) service;
            }
        }
        return null;
    }

    public final int getColor(int id) { return getResources().getColor(id, null); }
    public final android.content.res.ColorStateList getColorStateList(int id) { return getResources().getColorStateList(id, null); }
    public final android.graphics.drawable.Drawable getDrawable(int id) { return getResources().getDrawable(id, null); }
    public final CharSequence getText(int resId) { return getResources().getText(resId); }
    public Resources.Theme getTheme() { return getResources().newTheme(); }
    public void setTheme(int resid) {}
    public android.os.Looper getMainLooper() { return android.os.Looper.getMainLooper(); }
    public java.util.concurrent.Executor getMainExecutor() { return android.os.DesktopMainThread::post; }
    public int checkSelfPermission(String permission) { return PackageManager.PERMISSION_DENIED; }

    public void startActivity(Intent intent, android.os.Bundle options) { startActivity(intent); }

    /** Opens an address in the viewer's browser, or starts the app again when the intent says that. */
    public void startActivity(Intent intent) {
        if (intent != null && intent.isAppStart()) {
            com.lagradost.cloudstream3.desktop.shadowui.ShadowUi.INSTANCE.requestRestart();
            return;
        }
        if (intent != null && intent.getData() != null) {
            String url = intent.getData().toString();
            java.util.function.Consumer<String> handler = externalUrlHandler;
            if (handler != null) {
                handler.accept(url);
                return;
            }
            try {
                if (java.awt.Desktop.isDesktopSupported()) {
                    java.awt.Desktop desktop = java.awt.Desktop.getDesktop();
                    if (desktop.isSupported(java.awt.Desktop.Action.BROWSE)) {
                        desktop.browse(new java.net.URI(url));
                    }
                }
            } catch (Exception ignored) {
            }
        }
    }

    public static File getDefaultBaseDir() {
        String os = System.getProperty("os.name").toLowerCase();
        String basePath;
        if (os.contains("win")) {
            basePath = System.getenv("APPDATA");
            if (basePath == null || basePath.isEmpty()) {
                basePath = System.getProperty("user.home");
            }
            basePath = basePath + File.separator + "CloudStreamDesktop";
        } else if (os.contains("mac")) {
            basePath = System.getProperty("user.home") + "/Library/Application Support/CloudStreamDesktop";
        } else {
            basePath = System.getProperty("user.home") + "/.local/share/CloudStreamDesktop";
        }
        return new File(basePath);
    }
}
