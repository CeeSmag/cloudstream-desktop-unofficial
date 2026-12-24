package android.view;

import android.animation.Animator;
import android.animation.TimeInterpolator;
import android.animation.ValueAnimator;
import java.util.LinkedHashMap;
import java.util.Map;

/** Overlay of the pinned stub: really moves the view to what is asked, starting by itself as on Android. */
@android.annotation.Implemented
public class ViewPropertyAnimator {
    /** Reads and writes one property. */
    private interface Slot {
        float get(View view);

        void set(View view, float value);
    }

    private static Slot slot(java.util.function.ToDoubleFunction<View> get, java.util.function.BiConsumer<View, Float> set) {
        return new Slot() {
            @Override
            public float get(View view) { return (float) get.applyAsDouble(view); }

            @Override
            public void set(View view, float value) { set.accept(view, value); }
        };
    }

    private static final Slot ALPHA = slot(View::getAlpha, View::setAlpha);
    private static final Slot SCALE_X = slot(View::getScaleX, View::setScaleX);
    private static final Slot SCALE_Y = slot(View::getScaleY, View::setScaleY);
    private static final Slot MOVE_X = slot(View::getTranslationX, View::setTranslationX);
    private static final Slot MOVE_Y = slot(View::getTranslationY, View::setTranslationY);
    private static final Slot TURN = slot(View::getRotation, View::setRotation);
    private static final Slot LIFT = slot(View::getTranslationZ, View::setTranslationZ);

    private final View view;
    private Map<Slot, Float> targets = new LinkedHashMap<>();
    /** What runs now, by property: a new animation of the same property takes over. */
    private final Map<Slot, ValueAnimator> running = new LinkedHashMap<>();
    private long duration = 300L;
    private long startDelay = 0L;
    private TimeInterpolator interpolator;
    private Animator.AnimatorListener listener;
    private ValueAnimator.AnimatorUpdateListener updateListener;
    private Runnable startAction;
    private Runnable endAction;
    private boolean waiting = false;

    public ViewPropertyAnimator(View view) {
        this.view = view;
    }

    private ViewPropertyAnimator to(Slot slot, float value) {
        targets.put(slot, value);
        // Android starts at the next frame when start() is not called.
        if (!waiting) {
            waiting = true;
            view.post(() -> {
                if (waiting) {
                    start();
                }
            });
        }
        return this;
    }

    public ViewPropertyAnimator alpha(float value) { return to(ALPHA, value); }
    public ViewPropertyAnimator alphaBy(float value) { return to(ALPHA, view.getAlpha() + value); }
    public ViewPropertyAnimator scaleX(float value) { return to(SCALE_X, value); }
    public ViewPropertyAnimator scaleY(float value) { return to(SCALE_Y, value); }
    public ViewPropertyAnimator translationX(float value) { return to(MOVE_X, value); }
    public ViewPropertyAnimator translationXBy(float value) { return to(MOVE_X, view.getTranslationX() + value); }
    public ViewPropertyAnimator translationY(float value) { return to(MOVE_Y, value); }
    public ViewPropertyAnimator translationYBy(float value) { return to(MOVE_Y, view.getTranslationY() + value); }
    public ViewPropertyAnimator translationZ(float value) { return to(LIFT, value); }
    public ViewPropertyAnimator x(float value) { return to(MOVE_X, value - view.getLeft()); }
    public ViewPropertyAnimator y(float value) { return to(MOVE_Y, value - view.getTop()); }
    public ViewPropertyAnimator rotation(float value) { return to(TURN, value); }
    public ViewPropertyAnimator rotationBy(float value) { return to(TURN, view.getRotation() + value); }

    public ViewPropertyAnimator setDuration(long duration) {
        this.duration = duration;
        return this;
    }

    public long getDuration() { return duration; }

    public ViewPropertyAnimator setStartDelay(long startDelay) {
        this.startDelay = startDelay;
        return this;
    }

    public ViewPropertyAnimator setInterpolator(TimeInterpolator interpolator) {
        this.interpolator = interpolator;
        return this;
    }

    public ViewPropertyAnimator setListener(Animator.AnimatorListener listener) {
        this.listener = listener;
        return this;
    }

    public ViewPropertyAnimator setUpdateListener(ValueAnimator.AnimatorUpdateListener listener) {
        updateListener = listener;
        return this;
    }

    public ViewPropertyAnimator withLayer() { return this; }

    public ViewPropertyAnimator withStartAction(Runnable action) {
        startAction = action;
        return this;
    }

    public ViewPropertyAnimator withEndAction(Runnable action) {
        endAction = action;
        return this;
    }

    public void start() {
        waiting = false;
        Map<Slot, Float> now = targets;
        targets = new LinkedHashMap<>();
        Map<Slot, Float> from = new LinkedHashMap<>();
        ValueAnimator animator = ValueAnimator.ofFloat(0f, 1f).setDuration(duration);
        for (Slot slot : now.keySet()) {
            from.put(slot, slot.get(view));
            running.put(slot, animator);
        }
        animator.setStartDelay(startDelay);
        if (interpolator != null) {
            animator.setInterpolator(interpolator);
        }
        animator.addUpdateListener(moving -> {
            float at = (Float) moving.getAnimatedValue();
            now.forEach((slot, target) -> {
                if (running.get(slot) == moving) {
                    slot.set(view, from.get(slot) + (target - from.get(slot)) * at);
                }
            });
        });
        if (updateListener != null) {
            animator.addUpdateListener(updateListener);
        }
        tellThrough(animator);
        animator.start();
    }

    /** The actions run once and only if it was not cancelled, as Android's do. */
    private void tellThrough(ValueAnimator animator) {
        Runnable first = startAction;
        Runnable last = endAction;
        startAction = null;
        endAction = null;
        if (listener != null) {
            animator.addListener(listener);
        }
        animator.addListener(new android.animation.AnimatorListenerAdapter() {
            private boolean cancelled = false;

            @Override
            public void onAnimationStart(Animator animation) {
                if (first != null) {
                    first.run();
                }
            }

            @Override
            public void onAnimationCancel(Animator animation) { cancelled = true; }

            @Override
            public void onAnimationEnd(Animator animation) {
                running.values().removeIf(other -> other == animation);
                if (last != null && !cancelled) {
                    last.run();
                }
            }
        });
    }

    public void cancel() {
        waiting = false;
        targets = new LinkedHashMap<>();
        for (ValueAnimator animator : new java.util.LinkedHashSet<>(running.values())) {
            animator.cancel();
        }
    }
}
