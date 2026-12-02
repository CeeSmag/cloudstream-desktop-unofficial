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

    /**
     * Optional host hook that intercepts `startActivity(Intent)` URLs during a settings UI session
     * so the trusted desktop host can ask the user before opening any external link.
     */
    public static volatile java.util.function.Consumer<String> externalUrlHandler = null;

    private static final String DEFAULT_PACKAGE_NAME = "com.lagradost.cloudstream3.desktop";

    private final File baseDir;
    private final File filesDir;
    private final File cacheDir;
    private final Resources resources = new Resources();
    private final PackageManager packageManager = new PackageManager();
    private final ContentResolver contentResolver = new ContentResolver();
    private final android.view.WindowManager windowManager = new android.view.DesktopWindowManager();
    private final Map<String, SharedPreferences> preferences = new ConcurrentHashMap<>();

    public Context() {
        this(getDefaultBaseDir());
    }

    public Context(File baseDir) {
        this.baseDir = baseDir != null ? baseDir : getDefaultBaseDir();
        if (!this.baseDir.exists()) {
            this.baseDir.mkdirs();
        }
        this.filesDir = new File(this.baseDir, "files");
        if (!this.filesDir.exists()) {
            this.filesDir.mkdirs();
        }
        this.cacheDir = new File(this.baseDir, "cache");
        if (!this.cacheDir.exists()) {
            this.cacheDir.mkdirs();
        }
    }

    public String getString(int resId) {
        return resources.getString(resId);
    }

    public String getString(int resId, Object... formatArgs) {
        return resources.getString(resId, formatArgs);
    }

    public Context getApplicationContext() {
        return this;
    }

    public File getFilesDir() {
        return filesDir;
    }

    public File getCacheDir() {
        return cacheDir;
    }

    public File getDir(String name, int mode) {
        File dir = new File(baseDir, name);
        if (!dir.exists()) {
            dir.mkdirs();
        }
        return dir;
    }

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
        info.dataDir = baseDir.getAbsolutePath();
        info.sourceDir = baseDir.getAbsolutePath();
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
        return null;
    }

    public void startActivity(Intent intent) {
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
