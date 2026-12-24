package android.view;

import android.graphics.Rect;

/** Android's bits for where something sits in a box. Start and end are left and right on the desktop. */
@android.annotation.Implemented
public class Gravity {
    public static final int NO_GRAVITY = 0x0000;
    public static final int TOP = 0x30;
    public static final int BOTTOM = 0x50;
    public static final int LEFT = 0x03;
    public static final int RIGHT = 0x05;
    public static final int CENTER_VERTICAL = 0x10;
    public static final int FILL_VERTICAL = 0x70;
    public static final int CENTER_HORIZONTAL = 0x01;
    public static final int FILL_HORIZONTAL = 0x07;
    public static final int CENTER = 0x11;
    public static final int FILL = 0x77;
    public static final int START = 0x00800003;
    public static final int END = 0x00800005;
    public static final int HORIZONTAL_GRAVITY_MASK = 0x07;
    public static final int VERTICAL_GRAVITY_MASK = 0x70;
    public static final int RELATIVE_HORIZONTAL_GRAVITY_MASK = 0x00800007;

    private static final int RELATIVE = 0x00800000;

    public static int getAbsoluteGravity(int gravity, int layoutDirection) {
        return gravity & ~RELATIVE;
    }

    /** Places a box of {@code w} by {@code h} in {@code container}, as {@code gravity} says. */
    public static void apply(int gravity, int w, int h, Rect container, Rect outRect) {
        int left = container.left;
        int right = container.right;
        int top = container.top;
        int bottom = container.bottom;
        switch (gravity & HORIZONTAL_GRAVITY_MASK) {
            case FILL_HORIZONTAL: break;
            case LEFT: right = left + w; break;
            case RIGHT: left = right - w; break;
            default:
                left += (container.width() - w) / 2;
                right = left + w;
        }
        switch (gravity & VERTICAL_GRAVITY_MASK) {
            case FILL_VERTICAL: break;
            case TOP: bottom = top + h; break;
            case BOTTOM: top = bottom - h; break;
            default:
                top += (container.height() - h) / 2;
                bottom = top + h;
        }
        outRect.set(left, top, right, bottom);
    }

    /** The same, moved by {@code xAdj} and {@code yAdj} away from the edge it is at. */
    public static void apply(int gravity, int w, int h, Rect container, int xAdj, int yAdj, Rect outRect) {
        apply(gravity, w, h, container, outRect);
        boolean fromRight = (gravity & HORIZONTAL_GRAVITY_MASK) == RIGHT;
        boolean fromBottom = (gravity & VERTICAL_GRAVITY_MASK) == BOTTOM;
        outRect.offset(fromRight ? -xAdj : xAdj, fromBottom ? -yAdj : yAdj);
    }

    public static void apply(int gravity, int w, int h, Rect container, Rect outRect, int layoutDirection) {
        apply(gravity, w, h, container, outRect);
    }
}
