package android.view.animation;

import android.graphics.Matrix;

/** What an animation does to a view at one moment. */
@android.annotation.Implemented
public class Transformation {
    private final Matrix matrix = new Matrix();
    private float alpha = 1f;

    public Matrix getMatrix() { return matrix; }
    public float getAlpha() { return alpha; }
    public void setAlpha(float alpha) { this.alpha = alpha; }

    public void clear() {
        matrix.reset();
        alpha = 1f;
    }

    /** This one after {@code t}. */
    public void compose(Transformation t) {
        alpha *= t.alpha;
        matrix.preConcat(t.matrix);
    }
}
