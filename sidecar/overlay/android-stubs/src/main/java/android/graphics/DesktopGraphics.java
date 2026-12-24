package android.graphics;

/**
 * The host's drawing services. Desktop only. Installed once by the plugin settings host
 * ({@code sidecar.settingsui.SkiaGraphics}); the defaults need no fonts and no Skia, for tests and
 * for plugins that build views without ever showing them.
 */
public final class DesktopGraphics {
    /** Turns an image file into pixels. */
    public interface ImageDecoder {
        /** The picture, or {@code null} when the bytes are not an image that can be read. */
        Bitmap decode(byte[] bytes, int offset, int length);
    }

    private static volatile DesktopText text = new DesktopText.FixedWidth();
    private static volatile ImageDecoder images = (bytes, offset, length) -> null;

    private DesktopGraphics() {}

    public static void install(DesktopText newText, ImageDecoder newImages) {
        if (newText != null) {
            text = newText;
        }
        if (newImages != null) {
            images = newImages;
        }
    }

    public static DesktopText text() {
        return text;
    }

    public static ImageDecoder images() {
        return images;
    }
}
