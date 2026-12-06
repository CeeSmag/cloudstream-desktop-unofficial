package android.os;

/**
 * Overlay copy of the pinned android-stubs {@code android.os.Build}, keeping every pinned member
 * and adding standard fields plugins read for device/ABI detection ({@code FINGERPRINT}, ABI lists,
 * and {@code VERSION} metadata).
 */
public class Build {
    public static final String UNKNOWN = "unknown";
    public static final String MODEL = "SM-S918B";
    public static final String DEVICE = "dm3q";
    public static final String MANUFACTURER = "samsung";
    public static final String BRAND = "samsung";
    public static final String BOARD = "kalama";
    public static final String HARDWARE = "qcom";
    public static final String PRODUCT = "dm3qxxx";
    public static final String DISPLAY = "TP1A.220624.014.S918BXXU1AWBD";
    public static final String ID = "TP1A.220624.014";
    public static final String FINGERPRINT = "samsung/dm3qxxx/dm3q:13/TP1A.220624.014/S918BXXU1AWBD:user/release-keys";
    public static final String HOST = "BuildHost";
    public static final String USER = "BuildUser";
    public static final String TYPE = "user";
    public static final String TAGS = "release-keys";
    public static final String BOOTLOADER = UNKNOWN;
    public static final String CPU_ABI = "arm64-v8a";
    public static final String CPU_ABI2 = "armeabi-v7a";
    public static final String[] SUPPORTED_ABIS = new String[] { "arm64-v8a", "armeabi-v7a", "armeabi" };
    public static final String[] SUPPORTED_32_BIT_ABIS = new String[] { "armeabi-v7a", "armeabi" };
    public static final String[] SUPPORTED_64_BIT_ABIS = new String[] { "arm64-v8a" };
    public static final long TIME = 1672531200000L;

    public static class VERSION {
        public static final String RELEASE = "13";
        public static final int SDK_INT = 33;
        public static final String CODENAME = "REL";
        public static final String INCREMENTAL = "S918BXXU1AWBD";
        public static final String SECURITY_PATCH = "2023-06-01";
        public static final String BASE_OS = "";
        public static final int PREVIEW_SDK_INT = 0;
    }
}
