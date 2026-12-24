package android.animation;

import android.os.SystemClock;
import android.view.DesktopTicker;
import android.view.animation.AccelerateDecelerateInterpolator;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

/** Overlay of the pinned stub: a value that really moves from one to the next. */
@android.annotation.Implemented
public class ValueAnimator extends Animator {
    public static final int RESTART = 1;
    public static final int REVERSE = 2;
    public static final int INFINITE = -1;

    public interface AnimatorUpdateListener {
        void onAnimationUpdate(ValueAnimator animation);
    }

    private Object[] values = {0f, 1f};
    private TypeEvaluator<Object> evaluator;
    private Object animatedValue = 0f;
    private float fraction = 0f;
    private long duration = 300L;
    private long startDelay = 0L;
    private int repeatCount = 0;
    private int repeatMode = RESTART;
    private TimeInterpolator interpolator = new AccelerateDecelerateInterpolator();
    private final List<AnimatorUpdateListener> updateListeners = new CopyOnWriteArrayList<>();
    private DesktopTicker ticker;
    private boolean running = false;
    private boolean told = false;
    private int round = 0;

    public static ValueAnimator ofFloat(float... values) {
        ValueAnimator animator = new ValueAnimator();
        animator.setFloatValues(values);
        return animator;
    }

    public static ValueAnimator ofInt(int... values) {
        ValueAnimator animator = new ValueAnimator();
        animator.setIntValues(values);
        return animator;
    }

    public static ValueAnimator ofArgb(int... values) {
        ValueAnimator animator = ofInt(values);
        animator.setEvaluator(new ArgbEvaluator());
        return animator;
    }

    public static ValueAnimator ofObject(TypeEvaluator evaluator, Object... values) {
        ValueAnimator animator = new ValueAnimator();
        animator.setObjectValues(values);
        animator.setEvaluator(evaluator);
        return animator;
    }

    public void setFloatValues(float... values) {
        Object[] boxed = new Object[values.length];
        for (int i = 0; i < values.length; i++) {
            boxed[i] = values[i];
        }
        setObjectValues(boxed);
    }

    public void setIntValues(int... values) {
        Object[] boxed = new Object[values.length];
        for (int i = 0; i < values.length; i++) {
            boxed[i] = values[i];
        }
        setObjectValues(boxed);
    }

    public void setObjectValues(Object... values) {
        this.values = values.clone();
        if (values.length > 0) {
            animatedValue = values[0];
        }
    }

    /** What it starts from when the plugin only said where it should end. */
    protected Object startValue(Object only) { return only; }

    @SuppressWarnings("unchecked")
    public void setEvaluator(TypeEvaluator value) { evaluator = value; }

    public Object getAnimatedValue() { return animatedValue; }
    public Object getAnimatedValue(String propertyName) { return animatedValue; }
    public float getAnimatedFraction() { return fraction; }

    @Override
    public ValueAnimator setDuration(long duration) {
        this.duration = duration;
        return this;
    }

    @Override public long getDuration() { return duration; }
    @Override public long getStartDelay() { return startDelay; }
    @Override public void setStartDelay(long startDelay) { this.startDelay = startDelay; }
    @Override public void setInterpolator(TimeInterpolator value) { interpolator = value; }
    public TimeInterpolator getInterpolator() { return interpolator; }
    public void setRepeatCount(int value) { repeatCount = value; }
    public int getRepeatCount() { return repeatCount; }
    public void setRepeatMode(int value) { repeatMode = value; }
    public int getRepeatMode() { return repeatMode; }

    public void addUpdateListener(AnimatorUpdateListener listener) {
        if (listener != null) {
            updateListeners.add(listener);
        }
    }

    public void removeUpdateListener(AnimatorUpdateListener listener) { updateListeners.remove(listener); }
    public void removeAllUpdateListeners() { updateListeners.clear(); }
    @Override public boolean isRunning() { return running; }

    @Override
    public void start() {
        if (ticker != null) {
            ticker.stop();
        }
        if (values.length == 1) {
            values = new Object[] {startValue(values[0]), values[0]};
        }
        running = true;
        told = false;
        round = 0;
        long begun = SystemClock.uptimeMillis();
        long whole = startDelay + (repeatCount < 0 ? Integer.MAX_VALUE : duration * (repeatCount + 1L));
        ticker = DesktopTicker.start(whole, done -> step(SystemClock.uptimeMillis() - begun - startDelay, done));
    }

    private void step(long passed, float done) {
        if (!running || passed < 0 && done < 1f) {
            return;
        }
        if (!told) {
            told = true;
            tellStart();
        }
        float along = duration <= 0 ? repeatCount + 1f : (float) passed / duration;
        int lap = done >= 1f ? Math.max(0, repeatCount) : (int) along;
        if (lap > round) {
            round = lap;
            tellRepeat();
        }
        float part = done >= 1f ? 1f : along - lap;
        show(repeatMode == REVERSE && lap % 2 == 1 ? 1f - part : part);
        if (done >= 1f && running) {
            running = false;
            tellEnd();
        }
    }

    private void show(float part) {
        fraction = interpolator != null ? interpolator.getInterpolation(part) : part;
        animatedValue = valueAt(fraction);
        apply(animatedValue);
        for (AnimatorUpdateListener listener : updateListeners) {
            listener.onAnimationUpdate(this);
        }
    }

    /** For {@link ObjectAnimator}: puts the value where it belongs. */
    protected void apply(Object value) {}

    private Object valueAt(float at) {
        if (values.length == 0) {
            return animatedValue;
        }
        float place = at * (values.length - 1);
        int from = Math.max(0, Math.min(values.length - 2, (int) place));
        Object a = values[from];
        Object b = values[Math.min(values.length - 1, from + 1)];
        float between = place - from;
        if (evaluator != null) {
            return evaluator.evaluate(between, a, b);
        }
        if (a instanceof Integer && b instanceof Integer) {
            return Math.round((Integer) a + ((Integer) b - (Integer) a) * between);
        }
        if (a instanceof Number && b instanceof Number) {
            return ((Number) a).floatValue() + (((Number) b).floatValue() - ((Number) a).floatValue()) * between;
        }
        return between < 1f ? a : b;
    }

    @Override
    public void cancel() {
        if (!running) {
            return;
        }
        running = false;
        if (ticker != null) {
            ticker.stop();
        }
        tellCancel();
        tellEnd();
    }

    @Override
    public void end() {
        if (!running) {
            start();
        }
        if (ticker != null) {
            ticker.stop();
        }
        step(duration, 1f);
    }

    public void reverse() {
        Object[] turned = new Object[values.length];
        for (int i = 0; i < values.length; i++) {
            turned[i] = values[values.length - 1 - i];
        }
        values = turned;
        start();
    }
}
