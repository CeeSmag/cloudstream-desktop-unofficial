package android.view.animation;

@android.annotation.Implemented
public class ScaleAnimation extends Animation {
    private final float fromX;
    private final float toX;
    private final float fromY;
    private final float toY;
    private final int pivotXType;
    private final float pivotXValue;
    private final int pivotYType;
    private final float pivotYValue;
    private float pivotX;
    private float pivotY;

    public ScaleAnimation(float fromX, float toX, float fromY, float toY) {
        this(fromX, toX, fromY, toY, 0f, 0f);
    }

    public ScaleAnimation(float fromX, float toX, float fromY, float toY, float pivotX, float pivotY) {
        this(fromX, toX, fromY, toY, ABSOLUTE, pivotX, ABSOLUTE, pivotY);
    }

    public ScaleAnimation(float fromX, float toX, float fromY, float toY,
            int pivotXType, float pivotXValue, int pivotYType, float pivotYValue) {
        this.fromX = fromX;
        this.toX = toX;
        this.fromY = fromY;
        this.toY = toY;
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
        t.getMatrix().setScale(fromX + (toX - fromX) * time, fromY + (toY - fromY) * time, pivotX, pivotY);
    }
}
