package android.graphics;

@android.annotation.Implemented
public class RectF {
    public float left;
    public float top;
    public float right;
    public float bottom;

    public RectF() {}

    public RectF(float left, float top, float right, float bottom) {
        set(left, top, right, bottom);
    }

    public RectF(RectF other) {
        set(other);
    }

    public RectF(Rect other) {
        set(other);
    }

    public void set(float left, float top, float right, float bottom) {
        this.left = left;
        this.top = top;
        this.right = right;
        this.bottom = bottom;
    }

    public void set(RectF other) {
        if (other != null) {
            set(other.left, other.top, other.right, other.bottom);
        }
    }

    public void set(Rect other) {
        if (other != null) {
            set(other.left, other.top, other.right, other.bottom);
        }
    }

    public void setEmpty() { set(0f, 0f, 0f, 0f); }
    public final boolean isEmpty() { return left >= right || top >= bottom; }
    public final float width() { return right - left; }
    public final float height() { return bottom - top; }
    public final float centerX() { return (left + right) * 0.5f; }
    public final float centerY() { return (top + bottom) * 0.5f; }
    public void offset(float dx, float dy) { set(left + dx, top + dy, right + dx, bottom + dy); }
    public void offsetTo(float x, float y) { set(x, y, x + width(), y + height()); }
    public void inset(float dx, float dy) { set(left + dx, top + dy, right - dx, bottom - dy); }

    public boolean contains(float x, float y) {
        return !isEmpty() && x >= left && x < right && y >= top && y < bottom;
    }

    @Override
    public String toString() {
        return "RectF(" + left + ", " + top + ", " + right + ", " + bottom + ")";
    }
}
