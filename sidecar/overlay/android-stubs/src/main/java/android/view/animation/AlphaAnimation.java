package android.view.animation;

@android.annotation.Implemented
public class AlphaAnimation extends Animation {
    private final float from;
    private final float to;

    public AlphaAnimation(float fromAlpha, float toAlpha) {
        from = fromAlpha;
        to = toAlpha;
    }

    @Override protected void applyTransformation(float time, Transformation t) { t.setAlpha(from + (to - from) * time); }
}
