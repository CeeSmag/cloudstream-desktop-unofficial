package android.view.animation;

import android.content.Context;
import android.util.AttributeSet;

@android.annotation.Implemented
public class BounceInterpolator implements Interpolator {
    public BounceInterpolator() {}

    public BounceInterpolator(Context context, AttributeSet attrs) {}

    private static float bounce(float t) { return t * t * 8f; }

    @Override
    public float getInterpolation(float input) {
        float t = input * 1.1226f;
        if (t < 0.3535f) {
            return bounce(t);
        } else if (t < 0.7408f) {
            return bounce(t - 0.54719f) + 0.7f;
        } else if (t < 0.9644f) {
            return bounce(t - 0.8526f) + 0.9f;
        }
        return bounce(t - 1.0435f) + 0.95f;
    }
}
