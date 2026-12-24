package android.content;

import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.res.AssetManager;
import android.content.res.Resources;
import java.io.File;

/**
 * Overlay of the pinned stub: a context that asks another one, as on Android, so that a plugin that
 * unwraps a context finds the activity below it.
 */
@android.annotation.Implemented
public class ContextWrapper extends Context {
    protected Context baseContext;

    /** Kept from the pinned stub: a wrapper that stands on nothing yet and answers for itself. */
    public ContextWrapper() {}

    public ContextWrapper(Context base) {
        baseContext = base;
    }

    protected void attachBaseContext(Context base) { baseContext = base; }
    public Context getBaseContext() { return baseContext; }

    @Override
    public Context getApplicationContext() {
        return baseContext != null ? baseContext.getApplicationContext() : super.getApplicationContext();
    }

    @Override public File getFilesDir() { return baseContext != null ? baseContext.getFilesDir() : super.getFilesDir(); }
    @Override public File getCacheDir() { return baseContext != null ? baseContext.getCacheDir() : super.getCacheDir(); }
    @Override public File getCodeCacheDir() { return baseContext != null ? baseContext.getCodeCacheDir() : super.getCodeCacheDir(); }
    @Override public File getNoBackupFilesDir() { return baseContext != null ? baseContext.getNoBackupFilesDir() : super.getNoBackupFilesDir(); }
    @Override public File getDataDir() { return baseContext != null ? baseContext.getDataDir() : super.getDataDir(); }
    @Override public File getExternalFilesDir(String type) { return baseContext != null ? baseContext.getExternalFilesDir(type) : super.getExternalFilesDir(type); }
    @Override public File getExternalCacheDir() { return baseContext != null ? baseContext.getExternalCacheDir() : super.getExternalCacheDir(); }
    @Override public File getDatabasePath(String name) { return baseContext != null ? baseContext.getDatabasePath(name) : super.getDatabasePath(name); }
    @Override public File getDir(String name, int mode) { return baseContext != null ? baseContext.getDir(name, mode) : super.getDir(name, mode); }

    @Override
    public SharedPreferences getSharedPreferences(String name, int mode) {
        return baseContext != null ? baseContext.getSharedPreferences(name, mode) : super.getSharedPreferences(name, mode);
    }

    @Override public Resources getResources() { return baseContext != null ? baseContext.getResources() : super.getResources(); }
    @Override public AssetManager getAssets() { return baseContext != null ? baseContext.getAssets() : super.getAssets(); }
    @Override public PackageManager getPackageManager() { return baseContext != null ? baseContext.getPackageManager() : super.getPackageManager(); }
    @Override public ApplicationInfo getApplicationInfo() { return baseContext != null ? baseContext.getApplicationInfo() : super.getApplicationInfo(); }
    @Override public ContentResolver getContentResolver() { return baseContext != null ? baseContext.getContentResolver() : super.getContentResolver(); }
    @Override public String getPackageName() { return baseContext != null ? baseContext.getPackageName() : super.getPackageName(); }

    @Override
    public Object getSystemService(String name) {
        if (LAYOUT_INFLATER_SERVICE.equals(name)) {
            return android.view.LayoutInflater.from(this);
        }
        return baseContext != null ? baseContext.getSystemService(name) : super.getSystemService(name);
    }

    @Override
    public void startActivity(Intent intent) {
        if (baseContext != null) {
            baseContext.startActivity(intent);
        } else {
            super.startActivity(intent);
        }
    }
}
