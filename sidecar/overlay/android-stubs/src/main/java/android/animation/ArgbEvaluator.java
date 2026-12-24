package android.animation;

/** From one colour to another. */
@android.annotation.Implemented
public class ArgbEvaluator implements TypeEvaluator<Object> {
    public static ArgbEvaluator getInstance() { return new ArgbEvaluator(); }

    private static double linear(int channel) { return Math.pow(channel / 255.0, 2.2); }

    private static int mixed(int from, int to, int shift, float fraction) {
        double a = linear(from >> shift & 0xff);
        double b = linear(to >> shift & 0xff);
        return (int) Math.round(Math.pow(a + (b - a) * fraction, 1.0 / 2.2) * 255.0) << shift;
    }

    @Override
    public Object evaluate(float fraction, Object startValue, Object endValue) {
        int from = (Integer) startValue;
        int to = (Integer) endValue;
        int alpha = Math.round((from >>> 24) + ((to >>> 24) - (from >>> 24)) * fraction);
        return alpha << 24 | mixed(from, to, 16, fraction) | mixed(from, to, 8, fraction) | mixed(from, to, 0, fraction);
    }
}
