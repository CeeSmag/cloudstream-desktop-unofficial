package android.view.animation;

@android.annotation.Implemented
public class RotateAnimation extends Animation {
    private final float from;
    private final float to;
    private final int pivotXType;
    private final float pivotXValue;
    private final int pivotYType;
    private final float pivotYValue;
    private float pivotX;
    private float pivotY;

    public RotateAnimation(float fromDegrees, float toDegrees) {
        this(fromDegrees, toDegrees, 0f, 0f);
    }

    public RotateAnimation(float fromDegrees, float toDegrees, float pivotX, float pivotY) {
        this(fromDegrees, toDegrees, ABSOLUTE, pivotX, ABSOLUTE, pivotY);
    }

    public RotateAnimation(float fromDegrees, float toDegrees, int pivotXType, float pivotXValue, int pivotYType, float pivotYValue) {
        from = fromDegrees;
        to = toDegrees;
        this.pivotXType = pivotXType;
        this.pivotXValue = pivotXValue;
        this.pivotYType = pivotYType;
        this.pivotYValue = pivotYValue;
    }

    @Override
    public void initialize(int width, int height, int parentWidth, int parentHeight) {
        pivotX = resolveSize(pivotXType, pivotXValue, width, parentWidth);
        pivotY = resolveSize(pivotYType, pivotYValue, height, parentHeight);
    }

    @Override
    protected void applyTransformation(float time, Transformation t) {
        t.getMatrix().setRotate(from + (to - from) * time, pivotX, pivotY);
    }
}
