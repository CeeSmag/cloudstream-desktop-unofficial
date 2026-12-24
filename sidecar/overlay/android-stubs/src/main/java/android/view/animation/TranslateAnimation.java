package android.view.animation;

@android.annotation.Implemented
public class TranslateAnimation extends Animation {
    private final int[] types;
    private final float[] values;
    private final float[] pixels;

    public TranslateAnimation(float fromXDelta, float toXDelta, float fromYDelta, float toYDelta) {
        this(ABSOLUTE, fromXDelta, ABSOLUTE, toXDelta, ABSOLUTE, fromYDelta, ABSOLUTE, toYDelta);
    }

    public TranslateAnimation(int fromXType, float fromXValue, int toXType, float toXValue,
            int fromYType, float fromYValue, int toYType, float toYValue) {
        types = new int[] {fromXType, toXType, fromYType, toYType};
        values = new float[] {fromXValue, toXValue, fromYValue, toYValue};
        pixels = values.clone();
    }

    @Override
    public void initialize(int width, int height, int parentWidth, int parentHeight) {
        for (int i = 0; i < types.length; i++) {
            pixels[i] = resolveSize(types[i], values[i], i < 2 ? width : height, i < 2 ? parentWidth : parentHeight);
        }
    }

    @Override
    protected void applyTransformation(float time, Transformation t) {
        t.getMatrix().setTranslate(pixels[0] + (pixels[1] - pixels[0]) * time, pixels[2] + (pixels[3] - pixels[2]) * time);
    }
}
