package android.graphics;

@android.annotation.Implemented
public class LinearGradient extends Shader {
    /** Read by the host's canvas. Desktop only. */
    public final float[] points;
    public final int[] colors;
    public final float[] stops;

    public LinearGradient(float x0, float y0, float x1, float y1, int[] colors, float[] positions, TileMode tile) {
        this.points = new float[] {x0, y0, x1, y1};
        this.colors = colors.clone();
        this.stops = positions != null ? positions.clone() : null;
    }

    public LinearGradient(float x0, float y0, float x1, float y1, int color0, int color1, TileMode tile) {
        this(x0, y0, x1, y1, new int[] {color0, color1}, null, tile);
    }
}
