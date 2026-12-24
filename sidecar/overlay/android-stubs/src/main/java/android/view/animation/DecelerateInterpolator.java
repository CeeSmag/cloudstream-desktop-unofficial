package android.view.animation;

import android.content.Context;
import android.util.AttributeSet;

@android.annotation.Implemented
public class DecelerateInterpolator implements Interpolator {
    private final float factor;

    public DecelerateInterpolator() {
        this(1f);
    }

    public DecelerateInterpolator(float factor) {
        this.factor = factor;
    }

    public DecelerateInterpolator(Context context, AttributeSet attrs) {
        this(1f);
    }

    @Override public float getInterpolation(float input) { return (float) (1.0 - Math.pow(1.0 - input, 2.0 * factor)); }
}
