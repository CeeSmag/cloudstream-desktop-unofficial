package android.graphics;

/**
 * What {@link Canvas} draws on. Desktop only: Android's canvas is native. The host draws with Skia
 * ({@code sidecar.settingsui.SkiaCanvas}), as Android does; tests record the calls.
 *
 * <p>Coordinates are pixels. Paint and path objects are read during the call and never kept.
 */
public interface DesktopCanvas {
    void save();

    /** Saves and makes everything drawn until the matching {@link #restore} {@code alpha} (0..1) opaque. */
    void saveLayerAlpha(float left, float top, float right, float bottom, float alpha);

    void restore();

    void concat(Matrix matrix);

    void clipRect(float left, float top, float right, float bottom);

    void clipPath(Path path);

    void drawColor(int color);

    void drawPath(Path path, Paint paint);

    void drawBitmap(Bitmap bitmap, RectF target, Paint paint);

    void drawText(DesktopTextLayout text, float x, float y);

    /** The soft shadow Android draws below a view with an elevation. */
    void drawShadow(Path outline, float elevation, float alpha);
}
