package android.content.pm;

import android.content.Intent;

@android.annotation.Implemented
public class PackageManager {
    public static final int PERMISSION_GRANTED = 0;
    public static final int PERMISSION_DENIED = -1;
    public static final String FEATURE_LEANBACK = "android.software.leanback";
    public static final String FEATURE_TOUCHSCREEN = "android.hardware.touchscreen";

    /** What starts this app again, for a plugin's "Save and restart"; no other app can be started. */
    public Intent getLaunchIntentForPackage(String packageName) {
        String own = android.content.DesktopContextProvider.INSTANCE.getContext().getPackageName();
        return own.equals(packageName) ? Intent.appStart(own) : null;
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
