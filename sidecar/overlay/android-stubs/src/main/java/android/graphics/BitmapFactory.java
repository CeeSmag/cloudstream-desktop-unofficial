package android.graphics;

import java.io.IOException;
import java.io.InputStream;

@android.annotation.Implemented
public class BitmapFactory {
    /** No picture a settings screen shows is larger; a plugin cannot make us read without end. */
    private static final int MAX_BYTES = 32 * 1024 * 1024;

    public static class Options {
        public boolean inJustDecodeBounds;
        public int inSampleSize;
        public int outWidth;
        public int outHeight;
        public Bitmap.Config inPreferredConfig = Bitmap.Config.ARGB_8888;
    }

    public static Bitmap decodeByteArray(byte[] data, int offset, int length) {
        if (data == null || offset < 0 || length <= 0 || offset > data.length - length) {
            return null;
        }
        return DesktopGraphics.images().decode(data, offset, length);
    }

    public static Bitmap decodeByteArray(byte[] data, int offset, int length, Options options) {
        Bitmap bitmap = decodeByteArray(data, offset, length);
        if (options == null || bitmap == null) {
            return bitmap;
        }
        options.outWidth = bitmap.getWidth();
        options.outHeight = bitmap.getHeight();
        return options.inJustDecodeBounds ? null : bitmap;
    }

    public static Bitmap decodeStream(InputStream stream) {
        if (stream == null) {
            return null;
        }
        try {
            byte[] bytes = stream.readNBytes(MAX_BYTES);
            return decodeByteArray(bytes, 0, bytes.length);
        } catch (IOException unreadable) {
            return null;
        }
    }
}
