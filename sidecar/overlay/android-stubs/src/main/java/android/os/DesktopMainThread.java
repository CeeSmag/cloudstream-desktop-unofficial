package android.os;

import java.util.concurrent.Callable;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * The one thread every view, dialog and {@link Handler} runs on, as on Android. Desktop only.
 *
 * <p>Nothing else may touch the views of an open settings screen: that is what makes the views, which
 * have no locks, safe. A plugin's mistake on it is logged and the thread goes on; on Android the app
 * would close.
 */
public final class DesktopMainThread {
    private static final String NAME = "plugin-main";
    private static final long WAIT_MILLIS = 5_000L;
    private static volatile Thread thread;
    private static final ScheduledThreadPoolExecutor EXECUTOR = create();

    private DesktopMainThread() {}

    private static ScheduledThreadPoolExecutor create() {
        ScheduledThreadPoolExecutor executor = new ScheduledThreadPoolExecutor(1, work -> {
            Thread created = new Thread(work, NAME);
            created.setDaemon(true);
            thread = created;
            return created;
        });
        executor.setRemoveOnCancelPolicy(true);
        return executor;
    }

    public static ScheduledThreadPoolExecutor executor() { return EXECUTOR; }

    public static boolean isCurrent() { return Thread.currentThread() == thread; }

    /** Runs {@code work} on the main thread after what is already waiting there. */
    public static ScheduledFuture<?> post(Runnable work) { return postDelayed(work, 0L); }

    public static ScheduledFuture<?> postDelayed(Runnable work, long delayMillis) {
        return EXECUTOR.schedule(() -> runLogged(work), Math.max(0L, delayMillis), TimeUnit.MILLISECONDS);
    }

    /** Now when this already is the main thread, else later on it: Android's {@code runOnUiThread}. */
    public static void runOrPost(Runnable work) {
        if (isCurrent()) {
            work.run();
        } else {
            post(work);
        }
    }

    /**
     * Now when this already is the main thread; from another one, on the main thread while the caller
     * waits a little, so that it finds the work done as it would on Android's main thread.
     */
    public static void runOrWait(Runnable work) { runOrWait(work, WAIT_MILLIS); }

    static void runOrWait(Runnable work, long waitMillis) {
        if (isCurrent()) {
            work.run();
            return;
        }
        // The wait can end while the work is running; what follows later must not run it again.
        AtomicBoolean isTaken = new AtomicBoolean();
        Runnable once = () -> {
            if (isTaken.compareAndSet(false, true)) {
                work.run();
            }
        };
        try {
            call(() -> {
                once.run();
                return null;
            }, waitMillis);
        } catch (TimeoutException busy) {
            // The main thread is busy, perhaps waiting for this very thread: let the work follow later.
            post(once);
        } catch (InterruptedException stopped) {
            Thread.currentThread().interrupt();
        } catch (RuntimeException mistake) {
            throw mistake;
        } catch (Exception mistake) {
            log(mistake);
        }
    }

    /** Runs {@code work} after what the main thread does now, or while the caller waits: see above. */
    public static void later(Runnable work) {
        if (isCurrent()) {
            post(work);
        } else {
            runOrWait(work);
        }
    }

    /** The answer of {@code work} from the main thread, waiting for it at most {@code timeoutMillis}. */
    public static <T> T call(Callable<T> work, long timeoutMillis) throws Exception {
        if (isCurrent()) {
            return work.call();
        }
        ScheduledFuture<T> pending = EXECUTOR.schedule(work, 0L, TimeUnit.MILLISECONDS);
        try {
            return pending.get(timeoutMillis, TimeUnit.MILLISECONDS);
        } catch (TimeoutException busy) {
            pending.cancel(false);
            throw busy;
        } catch (ExecutionException failed) {
            if (failed.getCause() instanceof Exception) {
                throw (Exception) failed.getCause();
            }
            throw failed;
        }
    }

    private static void runLogged(Runnable work) {
        try {
            work.run();
        } catch (Throwable mistake) {
            log(mistake);
        }
    }

    /**
     * Where a plugin's mistake on the main thread is reported: its kind and place, never its texts.
     * What a class or member that is missing is called is the exception: only that helps to add it.
     */
    public static void log(Throwable mistake) {
        StackTraceElement[] trace = mistake.getStackTrace();
        String missing = mistake instanceof LinkageError ? " (" + mistake.getMessage() + ")" : "";
        System.err.println("[plugin-ui] " + mistake.getClass().getName() + missing + (trace.length > 0 ? " at " + trace[0] : ""));
        if (mistake.getCause() != null && mistake.getCause() != mistake) {
            log(mistake.getCause());
        }
    }
}
