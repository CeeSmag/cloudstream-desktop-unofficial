package android.text.method;

@android.annotation.Implemented
public class ScrollingMovementMethod implements MovementMethod {
    private static final ScrollingMovementMethod INSTANCE = new ScrollingMovementMethod();

    public static MovementMethod getInstance() { return INSTANCE; }
}
