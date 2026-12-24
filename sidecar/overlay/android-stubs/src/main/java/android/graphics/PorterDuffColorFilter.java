package android.graphics;

@android.annotation.Implemented
public class PorterDuffColorFilter extends ColorFilter {
    private final int color;
    private final PorterDuff.Mode mode;

    public PorterDuffColorFilter(int color, PorterDuff.Mode mode) {
        this.color = color;
        this.mode = mode != null ? mode : PorterDuff.Mode.SRC_IN;
    }

    /** Desktop accessors for the host's canvas. */
    public int getColor() { return color; }
    public PorterDuff.Mode getMode() { return mode; }

    @Override
    public boolean equals(Object other) {
        return other instanceof PorterDuffColorFilter && ((PorterDuffColorFilter) other).color == color
            && ((PorterDuffColorFilter) other).mode == mode;
    }

    @Override
    public int hashCode() {
        return color * 31 + mode.hashCode();
    }
}
