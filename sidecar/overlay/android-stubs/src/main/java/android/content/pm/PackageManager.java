package android.content.pm;

import android.content.Intent;

@android.annotation.Implemented
public class PackageManager {
    public Intent getLaunchIntentForPackage(String packageName) {
        return null;
    }

    /**
     * The desktop is no Android device: it has none of Android's system features (TV/leanback,
     * touchscreen, telephony...), so plugins take their phone/PC code paths.
     */
    public boolean hasSystemFeature(String featureName) {
        return false;
    }

    public PackageInfo getPackageInfo(String packageName, int flags) {
        PackageInfo info = new PackageInfo();
        info.packageName = packageName;
        return info;
    }
}
