package android.os;

import java.io.File;

/** Android's shared storage; here a folder of the plugin runtime's own, the only one it may write. */
@android.annotation.Implemented
public class Environment {
    public static final String DIRECTORY_DOWNLOADS = "Download";
    public static final String DIRECTORY_PICTURES = "Pictures";
    public static final String DIRECTORY_MOVIES = "Movies";
    public static final String DIRECTORY_DOCUMENTS = "Documents";
    public static final String MEDIA_MOUNTED = "mounted";

    private Environment() {}

    public static File getExternalStorageDirectory() {
        return android.content.DesktopContextProvider.INSTANCE.getContext().getExternalFilesDir(null);
    }

    public static File getExternalStoragePublicDirectory(String type) {
        return android.content.DesktopContextProvider.INSTANCE.getContext().getExternalFilesDir(type);
    }

    public static String getExternalStorageState() { return MEDIA_MOUNTED; }
    public static File getDataDirectory() { return android.content.DesktopContextProvider.INSTANCE.getContext().getDataDir(); }
}
