package android.view;

import android.graphics.Rect;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

/**
 * Which view an arrow or the Tab key moves to: the one the plugin named, else the nearest in that
 * direction, by the rules of AOSP's {@code FocusFinder} (Apache License 2.0).
 */
final class FocusSearch {
    private FocusSearch() {}

    static View next(View root, View from, int direction) {
        View named = named(root, from, direction);
        if (named != null) {
            return named;
        }
        List<View> all = new ArrayList<>();
        collect(root, all);
        all.remove(from);
        if (all.isEmpty()) {
            return null;
        }
        if (direction == View.FOCUS_FORWARD || direction == View.FOCUS_BACKWARD) {
            return inOrder(all, from, direction == View.FOCUS_FORWARD);
        }
        return nearest(all, boxOf(from), direction);
    }

    private static View named(View root, View from, int direction) {
        int id = from.nextFocusId(direction);
        View named = id == View.NO_ID ? null : root.findViewById(id);
        return named != null && named.canTakeFocus() ? named : null;
    }

    static void collect(View view, List<View> into) {
        if (view.getVisibility() != View.VISIBLE) {
            return;
        }
        if (view.canTakeFocus()) {
            into.add(view);
        }
        if (view instanceof ViewGroup
                && ((ViewGroup) view).getDescendantFocusability() != ViewGroup.FOCUS_BLOCK_DESCENDANTS) {
            for (View child : ((ViewGroup) view).children) {
                collect(child, into);
            }
        }
    }

    private static Rect boxOf(View view) {
        int[] at = new int[2];
        view.getLocationInWindow(at);
        return new Rect(at[0], at[1], at[0] + view.getWidth(), at[1] + view.getHeight());
    }

    /** Tab: top to bottom, then left to right, and round again. */
    private static View inOrder(List<View> all, View from, boolean forward) {
        List<View> sorted = new ArrayList<>(all);
        sorted.add(from);
        sorted.sort(Comparator.comparingInt((View view) -> boxOf(view).top).thenComparingInt(view -> boxOf(view).left));
        int at = sorted.indexOf(from) + (forward ? 1 : -1);
        return sorted.get(Math.floorMod(at, sorted.size()));
    }

    private static View nearest(List<View> all, Rect from, int direction) {
        View best = null;
        Rect bestBox = null;
        for (View candidate : all) {
            Rect box = boxOf(candidate);
            if (isCandidate(from, box, direction) && (best == null || isBetter(direction, from, box, bestBox))) {
                best = candidate;
                bestBox = box;
            }
        }
        return best;
    }

    private static boolean isCandidate(Rect source, Rect dest, int direction) {
        switch (direction) {
            case View.FOCUS_LEFT:
                return (source.right > dest.right || source.left >= dest.right) && source.left > dest.left;
            case View.FOCUS_RIGHT:
                return (source.left < dest.left || source.right <= dest.left) && source.right < dest.right;
            case View.FOCUS_UP:
                return (source.bottom > dest.bottom || source.top >= dest.bottom) && source.top > dest.top;
            default:
                return (source.top < dest.top || source.bottom <= dest.top) && source.bottom < dest.bottom;
        }
    }

    private static boolean isBetter(int direction, Rect source, Rect first, Rect second) {
        if (beatsByBeam(direction, source, first, second)) {
            return true;
        }
        if (beatsByBeam(direction, source, second, first)) {
            return false;
        }
        return weighted(major(direction, source, first), minor(direction, source, first))
            < weighted(major(direction, source, second), minor(direction, source, second));
    }

    private static long weighted(long major, long minor) { return 13 * major * major + minor * minor; }

    private static boolean horizontal(int direction) {
        return direction == View.FOCUS_LEFT || direction == View.FOCUS_RIGHT;
    }

    /** What is straight ahead wins over what is nearer but to the side. */
    private static boolean beatsByBeam(int direction, Rect source, Rect first, Rect second) {
        if (!inBeam(direction, source, first) || inBeam(direction, source, second)) {
            return false;
        }
        if (!isAhead(direction, source, second) || horizontal(direction)) {
            return true;
        }
        return major(direction, source, first) < Math.max(1, farEdge(direction, source, second));
    }

    private static boolean inBeam(int direction, Rect a, Rect b) {
        return horizontal(direction) ? b.bottom > a.top && b.top < a.bottom : b.right > a.left && b.left < a.right;
    }

    private static boolean isAhead(int direction, Rect source, Rect dest) {
        switch (direction) {
            case View.FOCUS_LEFT: return source.left >= dest.right;
            case View.FOCUS_RIGHT: return source.right <= dest.left;
            case View.FOCUS_UP: return source.top >= dest.bottom;
            default: return source.bottom <= dest.top;
        }
    }

    private static int major(int direction, Rect source, Rect dest) {
        switch (direction) {
            case View.FOCUS_LEFT: return Math.max(0, source.left - dest.right);
            case View.FOCUS_RIGHT: return Math.max(0, dest.left - source.right);
            case View.FOCUS_UP: return Math.max(0, source.top - dest.bottom);
            default: return Math.max(0, dest.top - source.bottom);
        }
    }

    private static int farEdge(int direction, Rect source, Rect dest) {
        return direction == View.FOCUS_UP ? source.top - dest.top : dest.bottom - source.bottom;
    }

    private static int minor(int direction, Rect source, Rect dest) {
        return horizontal(direction) ? Math.abs(source.centerY() - dest.centerY())
            : Math.abs(source.centerX() - dest.centerX());
    }
}
