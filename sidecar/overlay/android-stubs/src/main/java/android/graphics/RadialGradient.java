package android.graphics;

@android.annotation.Implemented
public class RadialGradient extends Shader {
    /** Read by the host's canvas. Desktop only. */
    public final float centerX;
    public final float centerY;
    public final float radius;
    public final int[] colors;
    public final float[] stops;

    public RadialGradient(float centerX, float centerY, float radius, int[] colors, float[] stops, TileMode tile) {
        this.centerX = centerX;
        this.centerY = centerY;
        this.radius = radius;
        this.colors = colors.clone();
        this.stops = stops != null ? stops.clone() : null;
    }

    public RadialGradient(float centerX, float centerY, float radius, int center, int edge, TileMode tile) {
        this(centerX, centerY, radius, new int[] {center, edge}, null, tile);
    }
}
