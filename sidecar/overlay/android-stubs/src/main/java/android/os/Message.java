package android.os;

/** Overlay of the pinned {@code Message}: a message that knows the {@link Handler} it is for. */
@android.annotation.Implemented
public final class Message {
    public int what;
    public int arg1;
    public int arg2;
    public Object obj;
    private Handler target;
    private Runnable callback;
    private Bundle data;

    public Message() {}

    public static Message obtain() { return new Message(); }

    public static Message obtain(Handler h) {
        Message message = new Message();
        message.target = h;
        return message;
    }

    public static Message obtain(Handler h, int what) {
        Message message = obtain(h);
        message.what = what;
        return message;
    }

    public static Message obtain(Handler h, int what, Object obj) {
        Message message = obtain(h, what);
        message.obj = obj;
        return message;
    }

    public static Message obtain(Handler h, Runnable callback) {
        Message message = obtain(h);
        message.callback = callback;
        return message;
    }

    public Handler getTarget() { return target; }
    public void setTarget(Handler target) { this.target = target; }
    public Runnable getCallback() { return callback; }

    public Bundle getData() {
        if (data == null) {
            data = new Bundle();
        }
        return data;
    }

    public void setData(Bundle data) { this.data = data; }
    public void recycle() {}

    /**
     * Hands the message to its handler. Without one this does nothing, where Android would fail: on
     * Android {@code WebChromeClient.onCreateWindow} gets a message to send, which the desktop
     * WebView has no handler for.
     */
    public void sendToTarget() {
        if (target != null) {
            target.sendMessage(this);
        }
    }
}
