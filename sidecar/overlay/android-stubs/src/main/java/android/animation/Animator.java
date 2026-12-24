package android.animation;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

/** Overlay of the pinned stub: something that changes over time and tells its listeners. */
@android.annotation.Implemented
public abstract class Animator implements Cloneable {
    public static final long DURATION_INFINITE = -1L;

    public interface AnimatorListener {
        void onAnimationStart(Animator animation);

        void onAnimationEnd(Animator animation);

        void onAnimationCancel(Animator animation);

        void onAnimationRepeat(Animator animation);
    }

    private final List<AnimatorListener> listeners = new CopyOnWriteArrayList<>();

    public void addListener(AnimatorListener listener) {
        if (listener != null) {
            listeners.add(listener);
        }
    }

    public void removeListener(AnimatorListener listener) { listeners.remove(listener); }
    public void removeAllListeners() { listeners.clear(); }
    public ArrayList<AnimatorListener> getListeners() { return new ArrayList<>(listeners); }

    protected final void tellStart() { listeners.forEach(listener -> listener.onAnimationStart(this)); }
    protected final void tellEnd() { listeners.forEach(listener -> listener.onAnimationEnd(this)); }
    protected final void tellCancel() { listeners.forEach(listener -> listener.onAnimationCancel(this)); }
    protected final void tellRepeat() { listeners.forEach(listener -> listener.onAnimationRepeat(this)); }

    public void start() {}
    public void cancel() {}
    public void end() {}
    public abstract long getStartDelay();
    public abstract void setStartDelay(long startDelay);
    public abstract Animator setDuration(long duration);
    public abstract long getDuration();
    public abstract void setInterpolator(TimeInterpolator value);
    public abstract boolean isRunning();
    public boolean isStarted() { return isRunning(); }
    public void setTarget(Object target) {}
}
