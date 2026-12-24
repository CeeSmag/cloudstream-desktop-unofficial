package android.graphics;

@android.annotation.Implemented
public class SweepGradient extends Shader {
    /** Read by the host's canvas. Desktop only. */
    public final float centerX;
    public final float centerY;
    public final int[] colors;
    public final float[] stops;

    public SweepGradient(float centerX, float centerY, int[] colors, float[] positions) {
        this.centerX = centerX;
        this.centerY = centerY;
        this.colors = colors.clone();
        this.stops = positions != null ? positions.clone() : null;
    }
}
