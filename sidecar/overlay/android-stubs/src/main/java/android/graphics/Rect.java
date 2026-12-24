package android.graphics;

@android.annotation.Implemented
public final class Rect {
    public int left;
    public int top;
    public int right;
    public int bottom;

    public Rect() {}

    public Rect(int left, int top, int right, int bottom) {
        set(left, top, right, bottom);
    }

    public Rect(Rect other) {
        set(other);
    }

    public void set(int left, int top, int right, int bottom) {
        this.left = left;
        this.top = top;
        this.right = right;
        this.bottom = bottom;
    }

    public void set(Rect other) {
        if (other == null) {
            set(0, 0, 0, 0);
        } else {
            set(other.left, other.top, other.right, other.bottom);
        }
    }

    public void setEmpty() { set(0, 0, 0, 0); }
    public boolean isEmpty() { return left >= right || top >= bottom; }
    public int width() { return right - left; }
    public int height() { return bottom - top; }
    public int centerX() { return (left + right) >> 1; }
    public int centerY() { return (top + bottom) >> 1; }
    public float exactCenterX() { return (left + right) * 0.5f; }
    public float exactCenterY() { return (top + bottom) * 0.5f; }
    public void offset(int dx, int dy) { set(left + dx, top + dy, right + dx, bottom + dy); }
    public void offsetTo(int x, int y) { set(x, y, x + width(), y + height()); }
    public void inset(int dx, int dy) { set(left + dx, top + dy, right - dx, bottom - dy); }

    public boolean contains(int x, int y) {
        return !isEmpty() && x >= left && x < right && y >= top && y < bottom;
    }

    public boolean intersect(int l, int t, int r, int b) {
        if (left >= r || l >= right || top >= b || t >= bottom) {
            return false;
        }
        set(Math.max(left, l), Math.max(top, t), Math.min(right, r), Math.min(bottom, b));
        return true;
    }

    public boolean intersect(Rect other) {
        return intersect(other.left, other.top, other.right, other.bottom);
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof Rect && ((Rect) other).left == left && ((Rect) other).top == top
            && ((Rect) other).right == right && ((Rect) other).bottom == bottom;
    }

    @Override
    public int hashCode() {
        return ((left * 31 + top) * 31 + right) * 31 + bottom;
    }

    @Override
    public String toString() {
        return "Rect(" + left + ", " + top + " - " + right + ", " + bottom + ")";
    }
}
