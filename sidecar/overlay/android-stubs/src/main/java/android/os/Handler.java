package android.os;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ScheduledFuture;

/**
 * Overlay of the pinned {@code Handler}: work and messages for the one main thread
 * ({@link DesktopMainThread}), in order, each removable while it waits.
 */
@android.annotation.Implemented
public class Handler {
    public interface Callback {
        boolean handleMessage(Message msg);
    }

    /** Something waiting: work ({@code runnable}) or a message. */
    private static final class Entry {
        final Runnable runnable;
        final Message message;
        final Object token;
        ScheduledFuture<?> future;

        Entry(Runnable runnable, Message message, Object token) {
            this.runnable = runnable;
            this.message = message;
            this.token = token;
        }
    }

    private final Callback callback;
    /** What waits, oldest first. Guarded by itself. */
    private final List<Entry> waiting = new ArrayList<>();

    public Handler() {
        this(Looper.getMainLooper(), null);
    }

    public Handler(Callback callback) {
        this(Looper.getMainLooper(), callback);
    }

    public Handler(Looper looper) {
        this(looper, null);
    }

    public Handler(Looper looper, Callback callback) {
        this.callback = callback;
    }

    public final Looper getLooper() { return Looper.getMainLooper(); }

    private boolean enqueue(Entry entry, long delayMillis) {
        synchronized (waiting) {
            waiting.add(entry);
            // Scheduled under the lock: a run that starts at once still finds its entry to remove.
            entry.future = DesktopMainThread.postDelayed(() -> run(entry), delayMillis);
        }
        return true;
    }

    private void run(Entry entry) {
        synchronized (waiting) {
            if (!waiting.remove(entry)) {
                return;
            }
        }
        if (entry.runnable != null) {
            entry.runnable.run();
        } else {
            dispatchMessage(entry.message);
        }
    }

    public final boolean post(Runnable r) { return postDelayed(r, 0L); }

    public final boolean postDelayed(Runnable r, long delayMillis) {
        return r != null && enqueue(new Entry(r, null, null), delayMillis);
    }

    public final boolean postDelayed(Runnable r, Object token, long delayMillis) {
        return r != null && enqueue(new Entry(r, null, token), delayMillis);
    }

    public final boolean postAtTime(Runnable r, long uptimeMillis) {
        return postDelayed(r, uptimeMillis - SystemClock.uptimeMillis());
    }

    /** Before everything already waiting on Android; here simply next. */
    public final boolean postAtFrontOfQueue(Runnable r) { return post(r); }

    public final void removeCallbacks(Runnable r) { remove(r, null, true); }
    public final void removeCallbacks(Runnable r, Object token) { remove(r, token, token == null); }

    /** Everything with this token; everything at all when it is {@code null}. */
    public final void removeCallbacksAndMessages(Object token) { remove(null, token, token == null); }

    private void remove(Runnable runnable, Object token, boolean anyToken) {
        synchronized (waiting) {
            waiting.removeIf(entry -> {
                boolean matches = (runnable == null || entry.runnable == runnable)
                    && (anyToken || entry.token == token || entry.message != null && entry.message.obj == token);
                if (matches) {
                    entry.future.cancel(false);
                }
                return matches;
            });
        }
    }

    public final void removeMessages(int what) {
        synchronized (waiting) {
            waiting.removeIf(entry -> {
                boolean matches = entry.message != null && entry.message.what == what;
                if (matches) {
                    entry.future.cancel(false);
                }
                return matches;
            });
        }
    }

    public final boolean hasMessages(int what) {
        synchronized (waiting) {
            return waiting.stream().anyMatch(entry -> entry.message != null && entry.message.what == what);
        }
    }

    public final boolean hasCallbacks(Runnable r) {
        synchronized (waiting) {
            return waiting.stream().anyMatch(entry -> entry.runnable == r);
        }
    }

    public final Message obtainMessage() {
        Message message = Message.obtain();
        message.setTarget(this);
        return message;
    }

    public final Message obtainMessage(int what) { return obtainMessage(what, null); }

    public final Message obtainMessage(int what, Object obj) {
        Message message = obtainMessage();
        message.what = what;
        message.obj = obj;
        return message;
    }

    public final boolean sendEmptyMessage(int what) { return sendEmptyMessageDelayed(what, 0L); }

    public final boolean sendEmptyMessageDelayed(int what, long delayMillis) {
        return sendMessageDelayed(obtainMessage(what), delayMillis);
    }

    public final boolean sendMessage(Message msg) { return sendMessageDelayed(msg, 0L); }

    public final boolean sendMessageDelayed(Message msg, long delayMillis) {
        if (msg == null) {
            return false;
        }
        msg.setTarget(this);
        return enqueue(new Entry(null, msg, null), delayMillis);
    }

    public void handleMessage(Message msg) {}

    public void dispatchMessage(Message msg) {
        if (msg.getCallback() != null) {
            msg.getCallback().run();
        } else if (callback == null || !callback.handleMessage(msg)) {
            handleMessage(msg);
        }
    }
}
