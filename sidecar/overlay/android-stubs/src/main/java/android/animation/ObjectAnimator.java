package android.animation;

import android.view.View;

/**
 * Moves a property of a view: the ones Android's views have. Another object's setter is not called:
 * plugins run without reflection on the desktop.
 */
@android.annotation.Implemented
public class ObjectAnimator extends ValueAnimator {
    private Object target;
    private String property;

    public static ObjectAnimator ofFloat(Object target, String propertyName, float... values) {
        ObjectAnimator animator = of(target, propertyName);
        animator.setFloatValues(values);
        return animator;
    }

    public static ObjectAnimator ofFloat(Object target, android.util.Property property, float... values) {
        return ofFloat(target, property.getName(), values);
    }

    public static ObjectAnimator ofInt(Object target, String propertyName, int... values) {
        ObjectAnimator animator = of(target, propertyName);
        animator.setIntValues(values);
        return animator;
    }

    public static ObjectAnimator ofArgb(Object target, String propertyName, int... values) {
        ObjectAnimator animator = ofInt(target, propertyName, values);
        animator.setEvaluator(new ArgbEvaluator());
        return animator;
    }

    private static ObjectAnimator of(Object target, String property) {
        ObjectAnimator animator = new ObjectAnimator();
        animator.target = target;
        animator.property = property;
        return animator;
    }

    @Override public void setTarget(Object target) { this.target = target; }
    public Object getTarget() { return target; }
    public void setPropertyName(String propertyName) { property = propertyName; }
    public String getPropertyName() { return property; }

    @Override
    public ObjectAnimator setDuration(long duration) {
        super.setDuration(duration);
        return this;
    }

    @Override
    protected Object startValue(Object only) {
        if (!(target instanceof View)) {
            return only;
        }
        View view = (View) target;
        switch (property) {
            case "alpha": return view.getAlpha();
            case "translationX": return view.getTranslationX();
            case "translationY": return view.getTranslationY();
            case "scaleX": return view.getScaleX();
            case "scaleY": return view.getScaleY();
            case "rotation": return view.getRotation();
            default: return only;
        }
    }

    @Override
    protected void apply(Object value) {
        if (!(target instanceof View)) {
            return;
        }
        View view = (View) target;
        float number = value instanceof Number ? ((Number) value).floatValue() : 0f;
        switch (property) {
            case "alpha": view.setAlpha(number); break;
            case "translationX": view.setTranslationX(number); break;
            case "translationY": view.setTranslationY(number); break;
            case "scaleX": view.setScaleX(number); break;
            case "scaleY": view.setScaleY(number); break;
            case "rotation": view.setRotation(number); break;
            case "scrollX": view.setScrollX(Math.round(number)); break;
            case "scrollY": view.setScrollY(Math.round(number)); break;
            case "elevation": view.setElevation(number); break;
            case "backgroundColor": view.setBackgroundColor(((Number) value).intValue()); break;
            case "progress":
                if (view instanceof android.widget.ProgressBar) {
                    ((android.widget.ProgressBar) view).setProgress(Math.round(number));
                }
                break;
            default: break;
        }
    }
}
