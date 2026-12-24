package android.view.animation;

import android.content.Context;
import android.util.AttributeSet;

@android.annotation.Implemented
public class AccelerateInterpolator implements Interpolator {
    private final float factor;

    public AccelerateInterpolator() {
        this(1f);
    }

    public AccelerateInterpolator(float factor) {
        this.factor = factor;
    }

    public AccelerateInterpolator(Context context, AttributeSet attrs) {
        this(1f);
    }

    @Override public float getInterpolation(float input) { return (float) Math.pow(input, 2.0 * factor); }
}
