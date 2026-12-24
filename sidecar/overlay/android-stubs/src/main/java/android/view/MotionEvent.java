package android.view;

/**
 * Minimal Android {@code MotionEvent} implementation for touch dispatch on desktop stubs.
 *
 * <p>Carries the standard action, coordinate, timing, meta-state and source fields expected by
 * {@link View#dispatchTouchEvent(MotionEvent)} and synthetic pointer helpers.
 */
@android.annotation.Implemented
public final class MotionEvent {
    public static final int ACTION_MASK = 0xff;
    public static final int ACTION_DOWN = 0;
    public static final int ACTION_UP = 1;
    public static final int ACTION_MOVE = 2;
    public static final int ACTION_CANCEL = 3;
    public static final int ACTION_OUTSIDE = 4;
    public static final int ACTION_POINTER_DOWN = 5;
    public static final int ACTION_POINTER_UP = 6;
    public static final int ACTION_POINTER_INDEX_MASK = 0xff00;
    public static final int ACTION_POINTER_INDEX_SHIFT = 8;

    private final long downTime;
    private final long eventTime;
    private final int action;
    private final float x;
    private final float y;
    private final int metaState;
    /** Where the event is in the window; {@link #x} and {@link #y} are in the view's own coordinates. */
    private float rawX;
    private float rawY;
    private int source;
    private boolean recycled;

    private MotionEvent(
        long downTime,
        long eventTime,
        int action,
        float x,
        float y,
        int metaState
    ) {
        this.downTime = downTime;
        this.eventTime = eventTime;
        this.action = action;
        this.x = x;
        this.y = y;
        this.metaState = metaState;
        this.rawX = x;
        this.rawY = y;
    }

    /** Android platform factory matching {@code MotionEvent.obtain(long, long, int, float, float, int)}. */
    public static MotionEvent obtain(
        long downTime,
        long eventTime,
        int action,
        float x,
        float y,
        int metaState
    ) {
        return new MotionEvent(downTime, eventTime, action, x, y, metaState);
    }

    public static MotionEvent obtain(MotionEvent other) {
        if (other == null) {
            throw new IllegalArgumentException("other must not be null");
        }
        MotionEvent copy = new MotionEvent(
            other.downTime,
            other.eventTime,
            other.action,
            other.x,
            other.y,
            other.metaState
        );
        copy.source = other.source;
        copy.rawX = other.rawX;
        copy.rawY = other.rawY;
        return copy;
    }

    /** The same event for a view whose corner is elsewhere: its place in the window stays. */
    MotionEvent moved(int newAction, float newX, float newY) {
        MotionEvent copy = new MotionEvent(downTime, eventTime, newAction, newX, newY, metaState);
        copy.source = source;
        copy.rawX = rawX;
        copy.rawY = rawY;
        return copy;
    }

    public long getDownTime() {
        return downTime;
    }

    public long getEventTime() {
        return eventTime;
    }

    public int getAction() {
        return action;
    }

    public int getActionMasked() {
        return action & ACTION_MASK;
    }

    public int getActionIndex() {
        return (action & ACTION_POINTER_INDEX_MASK) >> ACTION_POINTER_INDEX_SHIFT;
    }

    public float getX() {
        return x;
    }

    public float getY() {
        return y;
    }

    public float getX(int pointerIndex) {
        return x;
    }

    public float getY(int pointerIndex) {
        return y;
    }

    public int getPointerId(int pointerIndex) {
        return 0;
    }

    public int findPointerIndex(int pointerId) {
        return pointerId == 0 ? 0 : -1;
    }

    public float getRawX() {
        return rawX;
    }

    public float getRawY() {
        return rawY;
    }

    public int getMetaState() {
        return metaState;
    }

    public int getPointerCount() {
        return 1;
    }

    public int getSource() {
        return source;
    }

    public void setSource(int source) {
        this.source = source;
    }

    public boolean isRecycled() {
        return recycled;
    }

    public void recycle() {
        this.recycled = true;
    }
}
