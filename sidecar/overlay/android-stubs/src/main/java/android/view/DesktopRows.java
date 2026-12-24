package android.view;

import android.graphics.Rect;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

/**
 * The part a {@code ListView} and a {@code RecyclerView} share: only the rows in sight exist, and a
 * row that leaves is used again for one that comes. Desktop only.
 *
 * <p>"Along" is the direction the list scrolls in. Not thread safe: a view's, on the main thread.
 */
public final class DesktopRows {
    /** Where the rows come from. */
    public interface Source {
        int count();

        int typeOf(int position);

        /** The view of a row; {@code reuse} is one of the same type that is free, or {@code null}. */
        View viewFor(int position, View reuse);

        /** Called when a view is no longer shown. */
        void released(View view);

        /** Room around a row, which decorations ask for. */
        void insets(View view, int position, Rect into);
    }

    private static final int MAX_POOL = 12;

    private final ViewGroup host;
    private final Source source;
    private final boolean sideways;
    private int columns = 1;
    private int gap = 0;
    /** Rows shown now, by position. */
    private final TreeMap<Integer, View> shown = new TreeMap<>();
    private final Map<View, Integer> types = new HashMap<>();
    private final Map<Integer, List<View>> pool = new HashMap<>();
    private int first = 0;
    /** Where the first line starts, along; never below the top. */
    private int offset = 0;
    private boolean stale = false;

    public DesktopRows(ViewGroup host, Source source, boolean sideways) {
        this.host = host;
        this.source = source;
        this.sideways = sideways;
    }

    public void setColumns(int columns) {
        this.columns = Math.max(1, columns);
        changed();
    }

    public void setGap(int gap) {
        this.gap = gap;
        host.requestLayout();
    }

    /** The data is another one: every row is filled again at the next layout. */
    public void changed() {
        stale = true;
        host.requestLayout();
    }

    /** Another source of rows: nothing old may be used again. */
    public void reset() {
        for (View view : new ArrayList<>(shown.values())) {
            host.removeView(view);
            source.released(view);
        }
        shown.clear();
        types.clear();
        pool.clear();
        first = 0;
        offset = 0;
        host.requestLayout();
    }

    public void scrollTo(int position, int at) {
        first = Math.max(0, Math.min(position, source.count() - 1)) / columns * columns;
        offset = at;
        host.requestLayout();
    }

    public int firstPosition() { return first; }
    public int lastPosition() { return shown.isEmpty() ? -1 : shown.lastKey(); }
    public View viewAt(int position) { return shown.get(position); }

    public int positionOf(View view) {
        for (Map.Entry<Integer, View> entry : shown.entrySet()) {
            if (entry.getValue() == view) {
                return entry.getKey();
            }
        }
        return -1;
    }

    private int startPadding() { return sideways ? host.getPaddingLeft() : host.getPaddingTop(); }
    private int endPadding() { return sideways ? host.getPaddingRight() : host.getPaddingBottom(); }

    private int across(int width, int height) {
        int room = sideways ? height - host.getPaddingTop() - host.getPaddingBottom()
            : width - host.getPaddingLeft() - host.getPaddingRight();
        return Math.max(0, room);
    }

    private View obtain(int position) {
        View current = shown.get(position);
        int type = source.typeOf(position);
        if (current != null && !stale) {
            return current;
        }
        if (current != null && types.get(current) != type) {
            release(position);
            current = null;
        }
        View reuse = current;
        List<View> free = pool.get(type);
        if (reuse == null && free != null && !free.isEmpty()) {
            reuse = free.remove(free.size() - 1);
        }
        View view = source.viewFor(position, reuse);
        if (view != current) {
            if (current != null) {
                host.removeView(current);
            }
            shown.put(position, view);
            types.put(view, type);
            if (view.getParent() == null) {
                host.addView(view);
            }
        }
        return view;
    }

    private void release(int position) {
        View view = shown.remove(position);
        if (view == null) {
            return;
        }
        host.removeView(view);
        source.released(view);
        List<View> free = pool.computeIfAbsent(types.getOrDefault(view, 0), type -> new ArrayList<>());
        if (free.size() < MAX_POOL) {
            free.add(view);
        } else {
            types.remove(view);
        }
    }

    /** Measures a row and answers how much room it takes along, insets and margins included. */
    private int measure(View view, int position, int column, int along) {
        Rect in = insetsOf(view, position);
        ViewGroup.LayoutParams lp = view.getLayoutParams();
        int w = in.left + in.right;
        int h = in.top + in.bottom;
        int cell = Math.max(0, column - (sideways ? h : w));
        int wantedAcross = sideways ? lp.height : lp.width;
        int wantedAlong = sideways ? lp.width : lp.height;
        int acrossSpec = ViewGroup.getChildMeasureSpec(
            View.MeasureSpec.makeMeasureSpec(cell, View.MeasureSpec.EXACTLY), 0, wantedAcross);
        int alongSpec = wantedAlong >= 0 ? View.MeasureSpec.makeMeasureSpec(wantedAlong, View.MeasureSpec.EXACTLY)
            : wantedAlong == ViewGroup.LayoutParams.MATCH_PARENT && along > 0
                ? View.MeasureSpec.makeMeasureSpec(along, View.MeasureSpec.EXACTLY)
                : View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED);
        view.measure(sideways ? alongSpec : acrossSpec, sideways ? acrossSpec : alongSpec);
        return sideways ? view.getMeasuredWidth() + w : view.getMeasuredHeight() + h;
    }

    private Rect insetsOf(View view, int position) {
        Rect in = new Rect();
        source.insets(view, position, in);
        if (view.getLayoutParams() instanceof ViewGroup.MarginLayoutParams) {
            ViewGroup.MarginLayoutParams lp = (ViewGroup.MarginLayoutParams) view.getLayoutParams();
            in.set(in.left + lp.leftMargin, in.top + lp.topMargin, in.right + lp.rightMargin, in.bottom + lp.bottomMargin);
        }
        return in;
    }

    /** The size along of the line that starts at {@code start}: its largest row. */
    private int lineSize(int start, int column, int along) {
        int size = 0;
        for (int i = start; i < Math.min(start + columns, source.count()); i++) {
            size = Math.max(size, measure(obtain(i), i, column, along));
        }
        return size;
    }

    /** How long the list is along, but no further than {@code limit}. */
    public int measureAlong(int width, int height, int limit) {
        int column = across(width, height) / columns;
        int total = startPadding() + endPadding();
        for (int i = 0; i < source.count() && total < limit; i += columns) {
            total += lineSize(i, column, 0) + (i > 0 ? gap : 0);
        }
        return Math.min(total, limit);
    }

    /** Moves the rows; answers whether they moved. */
    public boolean scrollBy(int by) {
        int beforeFirst = first;
        int beforeOffset = offset;
        offset -= by;
        layout(host.getWidth(), host.getHeight());
        host.invalidate();
        return beforeFirst != first || beforeOffset != offset;
    }

    public boolean canScroll(int direction) {
        if (direction < 0) {
            return first > 0 || offset < 0;
        }
        if (shown.isEmpty()) {
            return false;
        }
        View last = shown.lastEntry().getValue();
        int end = sideways ? last.getRight() : last.getBottom();
        int room = (sideways ? host.getWidth() : host.getHeight()) - endPadding();
        return shown.lastKey() < source.count() - 1 || end > room;
    }

    /** Places the rows in sight and lets go of the others. */
    public void layout(int width, int height) {
        int count = source.count();
        int column = across(width, height) / columns;
        int room = (sideways ? width : height) - startPadding() - endPadding();
        if (first >= count) {
            first = Math.max(0, (count - 1) / columns * columns);
            offset = 0;
        }
        TreeMap<Integer, Integer> starts = place(count, column, room);
        for (Integer position : new ArrayList<>(shown.keySet())) {
            if (!starts.containsKey(position / columns * columns)) {
                release(position);
            }
        }
        stale = false;
        for (Map.Entry<Integer, View> row : shown.entrySet()) {
            put(row.getValue(), row.getKey(), starts.get(row.getKey() / columns * columns), column);
        }
    }

    /** Which lines are in sight and where they start; settles {@link #first} and {@link #offset}. */
    private TreeMap<Integer, Integer> place(int count, int column, int room) {
        while (offset > 0 && first > 0) {
            first -= columns;
            offset -= lineSize(first, column, room) + gap;
        }
        offset = Math.min(offset, 0);
        TreeMap<Integer, Integer> starts = new TreeMap<>();
        int at = offset;
        int line = first;
        while (line < count && at < room) {
            int size = lineSize(line, column, room);
            if (at + size <= 0 && line + columns < count) {
                // Scrolled out above; the next line is the first one now.
                first = line + columns;
                offset = at + size + gap;
            } else {
                starts.put(line, at);
            }
            at += size + gap;
            line += columns;
        }
        at -= starts.isEmpty() ? 0 : gap;
        // Beyond the end: the last row belongs at the bottom, with those above it in sight again.
        int missing = room - at;
        while (missing > 0 && (first > 0 || offset < 0)) {
            if (offset < 0) {
                int down = Math.min(missing, -offset);
                offset += down;
                missing -= down;
                starts.replaceAll((position, start) -> start + down);
            } else {
                first -= columns;
                offset = -(lineSize(first, column, room) + gap);
                starts.put(first, offset);
            }
        }
        return starts;
    }

    private void put(View view, int position, int start, int column) {
        Rect in = insetsOf(view, position);
        int side = (position % columns) * column;
        int x = sideways ? startPadding() + start + in.left : host.getPaddingLeft() + side + in.left;
        int y = sideways ? host.getPaddingTop() + side + in.top : startPadding() + start + in.top;
        view.layout(x, y, x + view.getMeasuredWidth(), y + view.getMeasuredHeight());
    }
}
