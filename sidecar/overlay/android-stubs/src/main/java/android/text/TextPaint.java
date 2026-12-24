package android.text;

@android.annotation.Implemented
public class TextPaint extends android.graphics.Paint {
    public int bgColor;
    public int linkColor;
    public float density = 1f;

    public TextPaint() {}

    public TextPaint(int flags) {
        super(flags);
    }

    public TextPaint(android.graphics.Paint p) {
        super(p);
    }

    public void set(TextPaint other) {
        super.set(other);
        bgColor = other.bgColor;
        linkColor = other.linkColor;
    }
}
