package android.view;

import android.os.DesktopMainThread;
import android.os.SystemClock;
import java.util.ArrayList;
import java.util.List;

/**
 * Moves everything that is animated, about 60 times a second, on the main thread, and only while
 * something is. Desktop only.
 */
public final class DesktopTicker {
    /** Called with how much of the time has passed, 0 to 1; the last call is always 1. */
    public interface Step {
        void at(float done);
    }

    private static final long FRAME_MILLIS = 16L;
    /** What moves now. Only used on the main thread. */
    private static final List<DesktopTicker> RUNNING = new ArrayList<>();
    private static volatile boolean active = false;

    private final long duration;
    private final Step step;
    private final long started = SystemClock.uptimeMillis();
    private boolean stopped = false;

    private DesktopTicker(long duration, Step step) {
        this.duration = duration;
        this.step = step;
    }

    /** Whether anything is moving, so the host keeps drawing. Any thread may ask. */
    public static boolean isActive() { return active; }

    /** Runs {@code step} until {@code duration} is over; at once and for good when it is 0. */
    public static DesktopTicker start(long duration, Step step) {
        DesktopTicker ticker = new DesktopTicker(duration, step);
        DesktopMainThread.runOrPost(() -> {
            if (duration <= 0L) {
                step.at(1f);
                return;
            }
            RUNNING.add(ticker);
            if (!active) {
                active = true;
                DesktopMainThread.postDelayed(DesktopTicker::tick, FRAME_MILLIS);
            }
        });
        return ticker;
    }

    public void stop() { stopped = true; }

    private static void tick() {
        long now = SystemClock.uptimeMillis();
        for (DesktopTicker ticker : new ArrayList<>(RUNNING)) {
            float done = Math.min(1f, (float) (now - ticker.started) / ticker.duration);
            if (!ticker.stopped) {
                try {
                    ticker.step.at(done);
                } catch (RuntimeException mistake) {
                    // One plugin's mistake must not freeze every other animation.
                    DesktopMainThread.log(mistake);
                    ticker.stopped = true;
                }
            }
            if (ticker.stopped || done >= 1f) {
                RUNNING.remove(ticker);
            }
        }
        active = !RUNNING.isEmpty();
        if (active) {
            DesktopMainThread.postDelayed(DesktopTicker::tick, FRAME_MILLIS);
        }
    }

    /** Forgets everything that moves: the screen it belongs to is gone. */
    public static void stopAll() {
        DesktopMainThread.runOrPost(() -> {
            for (DesktopTicker ticker : RUNNING) {
                ticker.stopped = true;
            }
        });
    }
}
