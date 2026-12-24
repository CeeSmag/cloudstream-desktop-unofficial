package android.view.animation;

import android.os.SystemClock;
import android.view.DesktopTicker;
import android.view.View;

/** Android's view animations: they change how a view is drawn, not the view. */
@android.annotation.Implemented
public abstract class Animation {
    public static final int INFINITE = -1;
    public static final int RESTART = 1;
    public static final int REVERSE = 2;
    public static final int START_ON_FIRST_FRAME = -1;
    public static final int ABSOLUTE = 0;
    public static final int RELATIVE_TO_SELF = 1;
    public static final int RELATIVE_TO_PARENT = 2;

    public interface AnimationListener {
        void onAnimationStart(Animation animation);

        void onAnimationEnd(Animation animation);

        void onAnimationRepeat(Animation animation);
    }

    private long duration = 0L;
    private long startOffset = 0L;
    private long startTime = START_ON_FIRST_FRAME;
    private int repeatCount = 0;
    private int repeatMode = RESTART;
    private boolean fillAfter = false;
    private boolean fillBefore = true;
    private Interpolator interpolator = new AccelerateDecelerateInterpolator();
    private AnimationListener listener;
    private View view;
    private DesktopTicker ticker;
    private int round = 0;
    private boolean started = false;
    private boolean ended = false;

    public Animation() {}

    public Animation(android.content.Context context, android.util.AttributeSet attrs) {}

    public void setDuration(long durationMillis) { duration = durationMillis; }
    public long getDuration() { return duration; }
    public void setStartOffset(long startOffset) { this.startOffset = startOffset; }
    public long getStartOffset() { return startOffset; }
    public void setStartTime(long startTimeMillis) { startTime = startTimeMillis; }
    public void setRepeatCount(int repeatCount) { this.repeatCount = repeatCount; }
    public void setRepeatMode(int repeatMode) { this.repeatMode = repeatMode; }
    public void setFillAfter(boolean fillAfter) { this.fillAfter = fillAfter; }
    public void setFillBefore(boolean fillBefore) { this.fillBefore = fillBefore; }
    public void setFillEnabled(boolean fillEnabled) {}
    public void setInterpolator(Interpolator i) { interpolator = i; }
    public Interpolator getInterpolator() { return interpolator; }
    public void setAnimationListener(AnimationListener listener) { this.listener = listener; }
    public boolean hasStarted() { return started; }
    public boolean hasEnded() { return ended; }

    public void cancel() {
        if (view != null) {
            view.clearAnimation();
        }
    }

    public void reset() {
        started = false;
        ended = false;
        round = 0;
        startTime = START_ON_FIRST_FRAME;
    }

    protected float resolveSize(int type, float value, int size, int parentSize) {
        return type == RELATIVE_TO_SELF ? size * value : type == RELATIVE_TO_PARENT ? parentSize * value : value;
    }

    protected void applyTransformation(float interpolatedTime, Transformation t) {}

    /** The size of the animated view is known now. */
    public void initialize(int width, int height, int parentWidth, int parentHeight) {}

    /** How long it runs all in all; endless ones for as long as they are seen. */
    long wholeTime() {
        return startOffset + (repeatCount < 0 ? Integer.MAX_VALUE : duration * (repeatCount + 1L));
    }

    /** Desktop: starts to redraw the view for as long as this runs. */
    public void attach(View target) {
        reset();
        view = target;
        startTime = SystemClock.uptimeMillis();
        ticker = DesktopTicker.start(wholeTime(), done -> {
            if (view == target) {
                step(target, done);
            }
        });
    }

    private void step(View target, float done) {
        long passed = SystemClock.uptimeMillis() - startTime - startOffset;
        if (!started && passed >= 0) {
            started = true;
            if (listener != null) {
                listener.onAnimationStart(this);
            }
        }
        int now = duration > 0 ? (int) Math.max(0, passed / duration) : 0;
        if (now > round && done < 1f) {
            round = now;
            if (listener != null) {
                listener.onAnimationRepeat(this);
            }
        }
        target.invalidate();
        if (done >= 1f && !ended) {
            ended = true;
            if (!fillAfter && target.getAnimation() == this) {
                target.clearAnimation();
            }
            if (listener != null) {
                listener.onAnimationEnd(this);
            }
        }
    }

    /** Desktop: the view has another animation or none. */
    public void detach() {
        View old = view;
        view = null;
        if (ticker != null) {
            ticker.stop();
        }
        if (old != null && started && !ended) {
            ended = true;
            if (listener != null) {
                listener.onAnimationEnd(this);
            }
        }
    }

    /** Desktop: what it does to its view now. */
    public Transformation current() {
        View target = view;
        if (target != null) {
            View parent = target.getParent() instanceof View ? (View) target.getParent() : target;
            initialize(target.getWidth(), target.getHeight(), parent.getWidth(), parent.getHeight());
        }
        Transformation t = new Transformation();
        at(SystemClock.uptimeMillis() - startTime, t);
        return t;
    }

    void at(long sinceStart, Transformation t) {
        long passed = sinceStart - startOffset;
        if (passed < 0 && !fillBefore) {
            return;
        }
        float along = duration <= 0 ? 1f : Math.max(0f, (float) passed / duration);
        int whole = (int) along;
        boolean over = repeatCount >= 0 && whole > repeatCount;
        float part = over ? 1f : along - whole;
        int lap = over ? repeatCount : whole;
        if (repeatMode == REVERSE && lap % 2 == 1) {
            part = 1f - part;
        }
        applyTransformation(interpolator != null ? interpolator.getInterpolation(part) : part, t);
    }
}
