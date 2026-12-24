package android.text.method;

@android.annotation.Implemented
public class LinkMovementMethod extends ScrollingMovementMethod {
    private static final LinkMovementMethod INSTANCE = new LinkMovementMethod();

    public static MovementMethod getInstance() { return INSTANCE; }
}
