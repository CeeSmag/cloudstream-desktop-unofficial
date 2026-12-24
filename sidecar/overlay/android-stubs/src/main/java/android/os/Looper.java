package android.os;

/** Overlay of the pinned {@code Looper}: there is one, the main thread's ({@link DesktopMainThread}). */
@android.annotation.Implemented
public class Looper {
    private static final Looper MAIN_LOOPER = new Looper();

    public static Looper getMainLooper() { return MAIN_LOOPER; }

    /** The main looper on the main thread and {@code null} elsewhere, which is how plugins ask where they are. */
    public static Looper myLooper() { return DesktopMainThread.isCurrent() ? MAIN_LOOPER : null; }

    public static void prepare() {}
    public static void loop() {}
    public void quit() {}
    public void quitSafely() {}
    public boolean isCurrentThread() { return DesktopMainThread.isCurrent(); }

    public Thread getThread() {
        Thread[] main = new Thread[1];
        try {
            DesktopMainThread.call(() -> main[0] = Thread.currentThread(), 1_000L);
        } catch (Exception busy) {
            return null;
        }
        return main[0];
    }
}
