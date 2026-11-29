package android.os;

@android.annotation.Implemented
public final class Message {
    public int what;
    public int arg1;
    public int arg2;
    public Object obj;

    public Message() {}

    public static Message obtain() {
        return new Message();
    }

    /**
     * Android hands the message to its target Handler. The stubs have no message queue and no
     * stub ever creates a message with a target (on Android, {@code WebChromeClient.onCreateWindow}
     * gets one, which the desktop WebView never calls), so this does nothing.
     */
    public void sendToTarget() {}
}
