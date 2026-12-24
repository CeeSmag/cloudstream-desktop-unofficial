package android.graphics;

import java.io.IOException;
import java.io.OutputStream;

/**
 * Overlay of the pinned {@code Bitmap} stub: real ARGB pixels, so QR codes, icons and pictures a
 * plugin makes are shown. At most {@link #MAX_PIXELS}, a plugin cannot fill the memory with one.
 */
@android.annotation.Implemented
public class Bitmap {
    public static final int MAX_PIXELS = 4096 * 4096;

    public enum Config { ALPHA_8, RGB_565, ARGB_4444, ARGB_8888, RGBA_F16, HARDWARE }

    public enum CompressFormat { JPEG, PNG, WEBP, WEBP_LOSSY, WEBP_LOSSLESS }

    private final int width;
    private final int height;
    private int[] pixels;
    private boolean recycled = false;
    private int generation = 1;

    /** An empty bitmap: kept from the pinned stub, which had no pixels. */
    public Bitmap() {
        this(1, 1);
    }

    private Bitmap(int width, int height) {
        this.width = width;
        this.height = height;
        this.pixels = new int[width * height];
    }

    public static Bitmap createBitmap(int width, int height, Config config) {
        if (width <= 0 || height <= 0) {
            throw new IllegalArgumentException("width and height must be > 0");
        }
        if ((long) width * height > MAX_PIXELS) {
            throw new IllegalArgumentException("bitmap is too large");
        }
        return new Bitmap(width, height);
    }

    public static Bitmap createBitmap(int[] colors, int width, int height, Config config) {
        Bitmap bitmap = createBitmap(width, height, config);
        bitmap.setPixels(colors, 0, width, 0, 0, width, height);
        return bitmap;
    }

    public static Bitmap createScaledBitmap(Bitmap src, int width, int height, boolean filter) {
        Bitmap scaled = createBitmap(width, height, Config.ARGB_8888);
        for (int y = 0; y < height; y++) {
            for (int x = 0; x < width; x++) {
                scaled.pixels[y * width + x] = src.pixels[(y * src.height / height) * src.width + x * src.width / width];
            }
        }
        return scaled;
    }

    public final int getWidth() { return width; }
    public final int getHeight() { return height; }
    public final Config getConfig() { return Config.ARGB_8888; }
    public final boolean isRecycled() { return recycled; }
    /** Another number after every change of the pixels. */
    public int getGenerationId() { return generation; }
    public final int getByteCount() { return width * height * 4; }

    public void recycle() {
        recycled = true;
        pixels = new int[0];
    }

    private void checkOpen() {
        if (recycled) {
            throw new IllegalStateException("Can't use a recycled bitmap");
        }
    }

    public int getPixel(int x, int y) {
        checkOpen();
        return pixels[index(x, y)];
    }

    public void setPixel(int x, int y, int color) {
        checkOpen();
        pixels[index(x, y)] = color;
        generation++;
    }

    private int index(int x, int y) {
        if (x < 0 || y < 0 || x >= width || y >= height) {
            throw new IllegalArgumentException("x, y must be inside the bitmap");
        }
        return y * width + x;
    }

    public void getPixels(int[] into, int offset, int stride, int x, int y, int w, int h) {
        checkOpen();
        for (int row = 0; row < h; row++) {
            System.arraycopy(pixels, (y + row) * width + x, into, offset + row * stride, w);
        }
    }

    public void setPixels(int[] from, int offset, int stride, int x, int y, int w, int h) {
        checkOpen();
        for (int row = 0; row < h; row++) {
            System.arraycopy(from, offset + row * stride, pixels, (y + row) * width + x, w);
        }
        generation++;
    }

    public void eraseColor(int color) {
        checkOpen();
        java.util.Arrays.fill(pixels, color);
        generation++;
    }

    /** The pixels themselves, for the host's canvas. Empty once recycled. Desktop only. */
    public int[] peekPixels() { return pixels; }

    /** Writes a PNG whatever {@code format} says: every reader of the others also reads PNG. */
    public boolean compress(CompressFormat format, int quality, OutputStream stream) {
        checkOpen();
        java.awt.image.BufferedImage image =
            new java.awt.image.BufferedImage(width, height, java.awt.image.BufferedImage.TYPE_INT_ARGB);
        image.setRGB(0, 0, width, height, pixels, 0, width);
        try {
            return javax.imageio.ImageIO.write(image, "png", stream);
        } catch (IOException notWritten) {
            return false;
        }
    }
}
