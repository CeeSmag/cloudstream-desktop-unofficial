package android.graphics;

@android.annotation.Stub
public class Path {
    public enum Direction {
        CW,
        CCW
    }

    private boolean empty = true;

    public Path() {}

    public Path(Path src) {
        if (src != null) {
            this.empty = src.empty;
        }
    }

    public void reset() {
        empty = true;
    }

    public void rewind() {
        empty = true;
    }

    public boolean isEmpty() {
        return empty;
    }

    public void moveTo(float x, float y) {
        empty = false;
    }

    public void rMoveTo(float dx, float dy) {
        empty = false;
    }

    public void lineTo(float x, float y) {
        empty = false;
    }

    public void rLineTo(float dx, float dy) {
        empty = false;
    }

    public void quadTo(float x1, float y1, float x2, float y2) {
        empty = false;
    }

    public void cubicTo(float x1, float y1, float x2, float y2, float x3, float y3) {
        empty = false;
    }

    public void addRect(float left, float top, float right, float bottom, Direction dir) {
        empty = false;
    }

    public void addCircle(float x, float y, float radius, Direction dir) {
        empty = false;
    }

    public void close() {}
}
