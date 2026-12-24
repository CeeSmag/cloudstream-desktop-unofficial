package android.view;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.content.res.DesktopTheme;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PorterDuff;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.RippleDrawable;
import android.graphics.drawable.StateListDrawable;
import android.os.Handler;
import android.util.AttributeSet;
import android.view.animation.Animation;
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Overlay of the pinned {@code View} stub: a view that is measured, laid out, drawn, touched and
 * focused by Android's rules (ported from AOSP's {@code View}, Apache License 2.0), so a plugin's
 * screen looks and behaves as it does in the official app.
 *
 * <p>Like Android's views it has no locks: once shown, only the main thread
 * ({@link android.os.DesktopMainThread}) may use it. Every change asks for a new picture through
 * {@link ShadowUi#bump}.
 */
@android.annotation.Implemented
public class View implements Drawable.Callback {
    public static final int NO_ID = -1;
    public static final int VISIBLE = 0;
    public static final int INVISIBLE = 4;
    public static final int GONE = 8;
    public static final int LAYER_TYPE_NONE = 0;
    public static final int LAYER_TYPE_SOFTWARE = 1;
    public static final int LAYER_TYPE_HARDWARE = 2;
    public static final int FOCUS_BACKWARD = 0x01;
    public static final int FOCUS_FORWARD = 0x02;
    public static final int FOCUS_LEFT = 0x11;
    public static final int FOCUS_UP = 0x21;
    public static final int FOCUS_RIGHT = 0x42;
    public static final int FOCUS_DOWN = 0x82;
    public static final int NOT_FOCUSABLE = 0;
    public static final int FOCUSABLE = 1;
    public static final int FOCUSABLE_AUTO = 0x10;
    public static final int LAYOUT_DIRECTION_LTR = 0;
    public static final int LAYOUT_DIRECTION_RTL = 1;
    public static final int LAYOUT_DIRECTION_LOCALE = 3;
    public static final int TEXT_ALIGNMENT_INHERIT = 0;
    public static final int TEXT_ALIGNMENT_GRAVITY = 1;
    public static final int TEXT_ALIGNMENT_TEXT_START = 2;
    public static final int TEXT_ALIGNMENT_TEXT_END = 3;
    public static final int TEXT_ALIGNMENT_CENTER = 4;
    public static final int TEXT_ALIGNMENT_VIEW_START = 5;
    public static final int TEXT_ALIGNMENT_VIEW_END = 6;
    public static final int OVER_SCROLL_ALWAYS = 0;
    public static final int OVER_SCROLL_IF_CONTENT_SCROLLS = 1;
    public static final int OVER_SCROLL_NEVER = 2;
    public static final int MEASURED_SIZE_MASK = 0x00ffffff;
    public static final int MEASURED_STATE_MASK = 0xff000000;
    public static final int MEASURED_STATE_TOO_SMALL = 0x01000000;

    private static final AtomicInteger NEXT_GENERATED_ID = new AtomicInteger(1);
    /** How long a scroll bar stays after scrolling. */
    private static final long SCROLL_BAR_MILLIS = 900L;
    private static final long LONG_PRESS_MILLIS = 400L;

    /** Android's names; the fields it also shows to subclasses. */
    protected int mPaddingLeft = 0;
    protected int mPaddingTop = 0;
    protected int mPaddingRight = 0;
    protected int mPaddingBottom = 0;
    protected Context mContext;
    ViewGroup.LayoutParams mLayoutParams;

    private int id = NO_ID;
    private boolean enabled = true;
    private Drawable background;
    private float alpha = 1.0f;
    private float translationX = 0f;
    private float translationY = 0f;
    private int minHeight = 0;
    private int minWidth = 0;
    private OnClickListener clickListener;
    private OnLongClickListener longClickListener;
    private OnFocusChangeListener focusChangeListener;
    private OnKeyListener keyListener;

    private int visibility = VISIBLE;
    private int layerType = LAYER_TYPE_NONE;
    private boolean clickable = false;
    private boolean longClickable = false;
    private int focusable = FOCUSABLE_AUTO;
    private boolean focusableInTouchMode = false;
    private boolean focused = false;
    private boolean selected = false;
    private boolean pressed = false;
    private boolean activated = false;
    private boolean hovered = false;
    private boolean verticalScrollBarEnabled = false;
    private boolean horizontalScrollBarEnabled = false;
    private boolean willNotDraw = false;
    private boolean clipToOutline = false;
    private boolean focusHighlight = true;
    private boolean longPressed = false;

    private ColorStateList backgroundTint;
    private PorterDuff.Mode backgroundTintMode;
    private Drawable foreground;
    private float translationZ = 0f;
    private float elevation = 0f;
    private float rotation = 0f;
    private float scaleX = 1f;
    private float scaleY = 1f;
    private float pivotX = Float.NaN;
    private float pivotY = Float.NaN;
    private int textAlignment = TEXT_ALIGNMENT_GRAVITY;
    private int nextFocusUpId = NO_ID;
    private int nextFocusDownId = NO_ID;
    private int nextFocusLeftId = NO_ID;
    private int nextFocusRightId = NO_ID;
    private int nextFocusForwardId = NO_ID;

    private int left = 0;
    private int top = 0;
    private int right = 0;
    private int bottom = 0;
    private int measuredWidth = 0;
    private int measuredHeight = 0;
    private int lastWidthSpec = Integer.MIN_VALUE;
    private int lastHeightSpec = Integer.MIN_VALUE;
    private boolean layoutRequested = true;
    private boolean laidOut = false;
    private int scrollX = 0;
    private int scrollY = 0;
    private long lastScrolled = 0L;

    private OnTouchListener touchListener;
    private OnHoverListener hoverListener;
    private OnApplyWindowInsetsListener insetsListener;
    private OnScrollChangeListener scrollListener;
    private List<OnLayoutChangeListener> layoutListeners;
    private List<OnAttachStateChangeListener> attachListeners;
    private Runnable pendingLongPress;
    private Animation animation;
    private ViewPropertyAnimator propertyAnimator;
    private Object tag;
    private android.util.SparseArray<Object> keyedTags;
    private CharSequence contentDescription;
    private ViewParent parent;
    private boolean attached = false;
    private int windowLeft = 0;
    private int windowTop = 0;
    private final ViewTreeObserver viewTreeObserver = new ViewTreeObserver();
    private final AtomicReference<Handler> handlerRef = new AtomicReference<>();

    public View() {
        this(null);
    }

    public View(Context context) {
        mContext = context != null ? context : android.content.DesktopContextProvider.INSTANCE.getContext();
    }

    /** Kept from the pinned stub, unchanged (not an Android signature). */
    public View(Context context, Object attrs) {
        this(context, attrs instanceof AttributeSet ? (AttributeSet) attrs : null);
    }

    public View(Context context, Object attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public View(Context context, AttributeSet attrs) {
        this(context);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, mContext);
        if (values != null) {
            ViewAttributes.INSTANCE.apply(this, values);
        }
    }

    /** Desktop: the attributes every view has, for widgets that set their own look first. */
    protected final void applyViewAttributes(DesktopAttributes values) { ViewAttributes.INSTANCE.apply(this, values); }

    public View(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public View(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this(context, attrs);
    }

    public interface OnClickListener {
        void onClick(View v);
    }

    public interface OnLongClickListener {
        boolean onLongClick(View v);
    }

    public interface OnFocusChangeListener {
        void onFocusChange(View v, boolean hasFocus);
    }

    public interface OnKeyListener {
        boolean onKey(View v, int keyCode, KeyEvent event);
    }

    /** The event is a {@link MotionEvent}; Android's signature, which plugins implement. */
    public interface OnTouchListener {
        boolean onTouch(View v, MotionEvent event);
    }

    public interface OnHoverListener {
        boolean onHover(View v, MotionEvent event);
    }

    public interface OnApplyWindowInsetsListener {
        WindowInsets onApplyWindowInsets(View v, WindowInsets insets);
    }

    public interface OnScrollChangeListener {
        void onScrollChange(View v, int scrollX, int scrollY, int oldScrollX, int oldScrollY);
    }

    public interface OnLayoutChangeListener {
        void onLayoutChange(View v, int left, int top, int right, int bottom,
            int oldLeft, int oldTop, int oldRight, int oldBottom);
    }

    public interface OnAttachStateChangeListener {
        void onViewAttachedToWindow(View v);

        void onViewDetachedFromWindow(View v);
    }

    /** How large a view may be: two bits of mode and a size, as Android packs them. */
    public static class MeasureSpec {
        private static final int MODE_SHIFT = 30;
        private static final int MODE_MASK = 0x3 << MODE_SHIFT;
        public static final int UNSPECIFIED = 0;
        public static final int EXACTLY = 1 << MODE_SHIFT;
        public static final int AT_MOST = 2 << MODE_SHIFT;

        public static int makeMeasureSpec(int size, int mode) { return (size & ~MODE_MASK) | (mode & MODE_MASK); }
        public static int getMode(int measureSpec) { return measureSpec & MODE_MASK; }
        public static int getSize(int measureSpec) { return measureSpec & ~MODE_MASK; }
    }

    public final Context getContext() { return mContext; }
    public android.content.res.Resources getResources() { return getContext().getResources(); }

    // ---- identity and state ----

    public int getId() { return id; }
    public void setId(int id) { this.id = id; }
    public Object getTag() { return tag; }
    public void setTag(Object tag) { this.tag = tag; }
    public Object getTag(int key) { return keyedTags != null ? keyedTags.get(key) : null; }

    public void setTag(int key, Object tag) {
        if (keyedTags == null) {
            keyedTags = new android.util.SparseArray<>();
        }
        keyedTags.put(key, tag);
    }

    public CharSequence getContentDescription() { return contentDescription; }
    public void setContentDescription(CharSequence text) { contentDescription = text; }
    public void setTooltipText(CharSequence text) {}
    public int getVisibility() { return visibility; }

    public void setVisibility(int visibility) {
        if (this.visibility == visibility) {
            return;
        }
        this.visibility = visibility;
        if (visibility != VISIBLE && hasFocus()) {
            clearFocus();
        }
        requestLayout();
    }

    /** Whether this view and everything around it is visible. */
    public boolean isShown() {
        View current = this;
        while (current.visibility == VISIBLE) {
            if (!(current.parent instanceof View)) {
                return true;
            }
            current = (View) current.parent;
        }
        return false;
    }

    public boolean isEnabled() { return enabled; }

    public void setEnabled(boolean enabled) {
        if (this.enabled != enabled) {
            this.enabled = enabled;
            if (!enabled) {
                pressed = false;
                if (focused) {
                    clearFocus();
                }
            }
            refreshDrawableState();
        }
    }

    public boolean isSelected() { return selected; }

    public void setSelected(boolean selected) {
        if (this.selected != selected) {
            this.selected = selected;
            refreshDrawableState();
            dispatchSetSelected(selected);
        }
    }

    protected void dispatchSetSelected(boolean selected) {}
    public boolean isPressed() { return pressed; }

    public void setPressed(boolean pressed) {
        if (this.pressed != pressed) {
            this.pressed = pressed;
            refreshDrawableState();
            dispatchSetPressed(pressed);
        }
    }

    protected void dispatchSetPressed(boolean pressed) {}
    public boolean isActivated() { return activated; }

    public void setActivated(boolean activated) {
        if (this.activated != activated) {
            this.activated = activated;
            refreshDrawableState();
        }
    }

    public boolean isHovered() { return hovered; }

    public void setHovered(boolean hovered) {
        if (this.hovered != hovered) {
            this.hovered = hovered;
            refreshDrawableState();
            onHoverChanged(hovered);
        }
    }

    public void onHoverChanged(boolean hovered) {}
    public void setOnHoverListener(OnHoverListener listener) { hoverListener = listener; }

    boolean dispatchHover(MotionEvent event) {
        return hoverListener != null && hoverListener.onHover(this, event);
    }

    protected int[] onCreateDrawableState(int extraSpace) {
        int[] states = new int[7 + extraSpace];
        int at = 0;
        if (enabled) { states[at++] = android.R.attr.state_enabled; }
        if (focused) { states[at++] = android.R.attr.state_focused; }
        if (selected) { states[at++] = android.R.attr.state_selected; }
        if (pressed) { states[at++] = android.R.attr.state_pressed; }
        if (activated) { states[at++] = android.R.attr.state_activated; }
        if (hovered) { states[at++] = android.R.attr.state_hovered; }
        states[at] = android.R.attr.state_window_focused;
        return states;
    }

    protected static int[] mergeDrawableStates(int[] baseState, int[] additionalState) {
        int at = baseState.length - 1;
        while (at >= 0 && baseState[at] == 0) {
            at--;
        }
        System.arraycopy(additionalState, 0, baseState, at + 1, additionalState.length);
        return baseState;
    }

    public final int[] getDrawableState() { return onCreateDrawableState(0); }

    public void refreshDrawableState() {
        drawableStateChanged();
        invalidate();
    }

    protected void drawableStateChanged() {
        int[] state = getDrawableState();
        if (background != null && background.isStateful()) {
            background.setState(state);
        }
        if (foreground != null && foreground.isStateful()) {
            foreground.setState(state);
        }
    }

    public void jumpDrawablesToCurrentState() {}

    // ---- padding, background and look ----

    public void setPadding(int left, int top, int right, int bottom) {
        if (mPaddingLeft != left || mPaddingTop != top || mPaddingRight != right || mPaddingBottom != bottom) {
            mPaddingLeft = left;
            mPaddingTop = top;
            mPaddingRight = right;
            mPaddingBottom = bottom;
            requestLayout();
        }
    }

    public void setPaddingRelative(int start, int top, int end, int bottom) { setPadding(start, top, end, bottom); }
    public int getPaddingLeft() { return mPaddingLeft; }
    public int getPaddingTop() { return mPaddingTop; }
    public int getPaddingRight() { return mPaddingRight; }
    public int getPaddingBottom() { return mPaddingBottom; }
    public int getPaddingStart() { return mPaddingLeft; }
    public int getPaddingEnd() { return mPaddingRight; }
    public Drawable getBackground() { return background; }

    /** A background with a padding of its own (a shape's, a dialog's) also sets the view's, as on Android. */
    public void setBackground(Drawable newBackground) {
        if (background == newBackground) {
            return;
        }
        if (background != null) {
            background.setCallback(null);
        }
        background = newBackground;
        if (newBackground != null) {
            newBackground.setCallback(this);
            newBackground.setState(getDrawableState());
            Rect padding = new Rect();
            if (newBackground.getPadding(padding)) {
                setPadding(padding.left, padding.top, padding.right, padding.bottom);
            }
            applyBackgroundTint();
        }
        requestLayout();
    }

    public void setBackgroundDrawable(Drawable background) { setBackground(background); }

    public void setBackgroundColor(int color) {
        if (background instanceof ColorDrawable) {
            ((ColorDrawable) background).setColor(color);
        } else {
            setBackground(new ColorDrawable(color));
        }
    }

    public void setBackgroundResource(int resid) {
        setBackground(resid == 0 ? null : getResources().getDrawable(resid, null));
    }

    public void setBackgroundTintList(ColorStateList tint) {
        backgroundTint = tint;
        applyBackgroundTint();
    }

    public ColorStateList getBackgroundTintList() { return backgroundTint; }

    public void setBackgroundTintMode(PorterDuff.Mode mode) {
        backgroundTintMode = mode;
        applyBackgroundTint();
    }

    private void applyBackgroundTint() {
        if (background != null && (backgroundTint != null || backgroundTintMode != null)) {
            if (backgroundTintMode != null) {
                background.setTintMode(backgroundTintMode);
            }
            background.setTintList(backgroundTint);
            background.setState(getDrawableState());
        }
        invalidate();
    }

    public Drawable getForeground() { return foreground; }

    public void setForeground(Drawable drawable) {
        foreground = drawable;
        if (drawable != null) {
            drawable.setCallback(this);
            drawable.setState(getDrawableState());
        }
        invalidate();
    }

    public float getAlpha() { return alpha; }

    public void setAlpha(float alpha) {
        this.alpha = Math.max(0f, Math.min(1f, alpha));
        invalidate();
    }

    public float getTranslationX() { return translationX; }

    public void setTranslationX(float value) {
        translationX = value;
        invalidate();
    }

    public float getTranslationY() { return translationY; }

    public void setTranslationY(float value) {
        translationY = value;
        invalidate();
    }

    public float getTranslationZ() { return translationZ; }

    public void setTranslationZ(float value) {
        translationZ = value;
        invalidate();
    }

    public float getElevation() { return elevation; }

    public void setElevation(float value) {
        elevation = value;
        invalidate();
    }

    public float getZ() { return elevation + translationZ; }
    public void setZ(float z) { setTranslationZ(z - elevation); }
    public float getX() { return left + translationX; }
    public void setX(float x) { setTranslationX(x - left); }
    public float getY() { return top + translationY; }
    public void setY(float y) { setTranslationY(y - top); }
    public float getRotation() { return rotation; }

    public void setRotation(float degrees) {
        rotation = degrees;
        invalidate();
    }

    public float getScaleX() { return scaleX; }

    public void setScaleX(float value) {
        scaleX = value;
        invalidate();
    }

    public float getScaleY() { return scaleY; }

    public void setScaleY(float value) {
        scaleY = value;
        invalidate();
    }

    public float getPivotX() { return Float.isNaN(pivotX) ? getWidth() / 2f : pivotX; }

    public void setPivotX(float value) {
        pivotX = value;
        invalidate();
    }

    public float getPivotY() { return Float.isNaN(pivotY) ? getHeight() / 2f : pivotY; }

    public void setPivotY(float value) {
        pivotY = value;
        invalidate();
    }

    /** From this view's coordinates to its parent's, without the parent's scrolling. */
    Matrix toParent() {
        Matrix matrix = new Matrix();
        if (scaleX != 1f || scaleY != 1f) {
            matrix.postScale(scaleX, scaleY, getPivotX(), getPivotY());
        }
        if (rotation != 0f) {
            matrix.postRotate(rotation, getPivotX(), getPivotY());
        }
        matrix.postTranslate(left + translationX, top + translationY);
        return matrix;
    }

    public final void setClipToOutline(boolean clip) {
        clipToOutline = clip;
        invalidate();
    }

    public final boolean getClipToOutline() { return clipToOutline; }

    /** The shape of the background, which the view may be cut to and casts its shadow from. */
    Path outline() {
        Path own = null;
        if (background != null) {
            background.setBounds(0, 0, getWidth(), getHeight());
            own = background.getDesktopOutline();
        }
        if (own != null) {
            return own;
        }
        Path box = new Path();
        box.addRect(0f, 0f, getWidth(), getHeight(), Path.Direction.CW);
        return box;
    }

    public void setLayerType(int layerType, Paint paint) { this.layerType = layerType; }
    public int getLayerType() { return layerType; }
    public void setKeepScreenOn(boolean keepScreenOn) {}
    public void setLayoutDirection(int layoutDirection) {}
    public int getLayoutDirection() { return LAYOUT_DIRECTION_LTR; }
    public void setTextDirection(int textDirection) {}
    public void setImportantForAccessibility(int mode) {}
    public void setAccessibilityDelegate(Object delegate) {}
    public void announceForAccessibility(CharSequence text) {}
    public void sendAccessibilityEvent(int eventType) {}
    public void setHapticFeedbackEnabled(boolean enabled) {}
    public boolean performHapticFeedback(int feedbackConstant) { return true; }
    public void setSoundEffectsEnabled(boolean enabled) {}
    public void playSoundEffect(int soundConstant) {}
    public void setSaveEnabled(boolean enabled) {}
    public void setOverScrollMode(int mode) {}
    public void setFitsSystemWindows(boolean fits) {}
    public void setSystemUiVisibility(int visibility) {}
    public void setOutlineProvider(Object provider) {}
    public void setStateListAnimator(Object animator) {}
    public int getTextAlignment() { return textAlignment; }

    public void setTextAlignment(int textAlignment) {
        this.textAlignment = textAlignment;
        requestLayout();
    }

    // ---- drawable callbacks ----

    @Override
    public void invalidateDrawable(Drawable who) { invalidate(); }

    public int getMinimumHeight() { return minHeight; }
    public int getMinimumWidth() { return minWidth; }

    public void setMinimumHeight(int minHeight) {
        this.minHeight = minHeight;
        requestLayout();
    }

    public void setMinimumWidth(int minWidth) {
        this.minWidth = minWidth;
        requestLayout();
    }

    /** Kept from the pinned stub; on Android only text views have it. */
    public void setMinHeight(int minHeight) { setMinimumHeight(minHeight); }
    public void setMinWidth(int minWidth) { setMinimumWidth(minWidth); }

    // ---- listeners and clicks ----

    public void setOnClickListener(OnClickListener listener) {
        clickListener = listener;
        // Android makes a view clickable even when it is given no listener.
        setClickable(true);
    }

    public OnClickListener getOnClickListener() { return clickListener; }
    public boolean hasOnClickListeners() { return clickListener != null; }

    public void setOnLongClickListener(OnLongClickListener listener) {
        longClickListener = listener;
        longClickable = true;
    }

    public OnLongClickListener getOnLongClickListener() { return longClickListener; }
    public void setOnFocusChangeListener(OnFocusChangeListener l) { focusChangeListener = l; }
    public OnFocusChangeListener getOnFocusChangeListener() { return focusChangeListener; }
    public void setOnKeyListener(OnKeyListener l) { keyListener = l; }
    public void setOnTouchListener(OnTouchListener l) { touchListener = l; }
    public void setOnScrollChangeListener(OnScrollChangeListener l) { scrollListener = l; }

    public void addOnLayoutChangeListener(OnLayoutChangeListener listener) {
        if (layoutListeners == null) {
            layoutListeners = new ArrayList<>();
        }
        if (!layoutListeners.contains(listener)) {
            layoutListeners.add(listener);
        }
    }

    public void removeOnLayoutChangeListener(OnLayoutChangeListener listener) {
        if (layoutListeners != null) {
            layoutListeners.remove(listener);
        }
    }

    public void addOnAttachStateChangeListener(OnAttachStateChangeListener listener) {
        if (attachListeners == null) {
            attachListeners = new ArrayList<>();
        }
        attachListeners.add(listener);
    }

    public void removeOnAttachStateChangeListener(OnAttachStateChangeListener listener) {
        if (attachListeners != null) {
            attachListeners.remove(listener);
        }
    }

    public boolean performClick() {
        if (clickListener == null) {
            return false;
        }
        clickListener.onClick(this);
        return true;
    }

    public boolean callOnClick() { return performClick(); }

    public boolean performLongClick() {
        return longClickListener != null && longClickListener.onLongClick(this);
    }

    public boolean isClickable() { return clickable; }

    public void setClickable(boolean clickable) { this.clickable = clickable; }

    public boolean isLongClickable() { return longClickable; }
    public void setLongClickable(boolean longClickable) { this.longClickable = longClickable; }

    // ---- touch ----

    public boolean dispatchTouchEvent(MotionEvent event) {
        if (event == null) {
            return false;
        }
        if (enabled && touchListener != null && touchListener.onTouch(this, event)) {
            return true;
        }
        return onTouchEvent(event);
    }

    /** Whether a point in this view's coordinates is on it. */
    final boolean contains(float x, float y) { return x >= 0 && y >= 0 && x < getWidth() && y < getHeight(); }

    public boolean onTouchEvent(MotionEvent event) {
        if (event == null || !(clickable || longClickable)) {
            return false;
        }
        if (!enabled) {
            // A disabled button still takes the touch: what lies behind it must not get it.
            setPressed(false);
            return true;
        }
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                setPressed(true);
                startLongPress();
                break;
            case MotionEvent.ACTION_MOVE:
                if (pressed && !contains(event.getX(), event.getY())) {
                    cancelPress();
                }
                break;
            case MotionEvent.ACTION_UP:
                boolean clicked = pressed && !longPressed;
                cancelPress();
                if (clicked) {
                    focusByTouch();
                    performClick();
                }
                break;
            case MotionEvent.ACTION_CANCEL:
                cancelPress();
                break;
            default:
                break;
        }
        return true;
    }

    /**
     * Android only focuses a view that can be focused by touch with its first tap and clicks it with
     * the second. Here one click does both: a mouse has no reason to click a button twice.
     */
    private void focusByTouch() {
        if (isFocusable() && focusableInTouchMode && !focused) {
            requestFocus();
        }
    }

    private void startLongPress() {
        longPressed = false;
        if (longClickListener == null) {
            return;
        }
        pendingLongPress = () -> {
            if (pressed) {
                longPressed = performLongClick();
            }
        };
        postDelayed(pendingLongPress, LONG_PRESS_MILLIS);
    }

    private void cancelPress() {
        if (pendingLongPress != null) {
            removeCallbacks(pendingLongPress);
            pendingLongPress = null;
        }
        setPressed(false);
    }

    public void cancelLongPress() {
        if (pendingLongPress != null) {
            removeCallbacks(pendingLongPress);
            pendingLongPress = null;
        }
    }

    // ---- keys and focus ----

    public boolean dispatchKeyEvent(KeyEvent event) {
        if (keyListener != null && enabled && keyListener.onKey(this, event.getKeyCode(), event)) {
            return true;
        }
        return event.getAction() == KeyEvent.ACTION_DOWN
            ? onKeyDown(event.getKeyCode(), event)
            : onKeyUp(event.getKeyCode(), event);
    }

    private static boolean isConfirmKey(int keyCode) {
        return keyCode == KeyEvent.KEYCODE_DPAD_CENTER || keyCode == KeyEvent.KEYCODE_ENTER
            || keyCode == KeyEvent.KEYCODE_SPACE || keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER;
    }

    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if (!isConfirmKey(keyCode) || !enabled || !clickable) {
            return false;
        }
        if (event.getRepeatCount() == 0) {
            setPressed(true);
        }
        return true;
    }

    public boolean onKeyUp(int keyCode, KeyEvent event) {
        if (!isConfirmKey(keyCode) || !enabled || !clickable || !pressed) {
            return false;
        }
        setPressed(false);
        performClick();
        return true;
    }

    public final boolean isFocusable() {
        return focusable == FOCUSABLE_AUTO ? clickable || focusableInTouchMode : focusable == FOCUSABLE;
    }

    public int getFocusable() { return focusable; }

    public void setFocusable(boolean focusable) { setFocusable(focusable ? FOCUSABLE : NOT_FOCUSABLE); }

    public void setFocusable(int focusable) {
        this.focusable = focusable;
        if (focusable == NOT_FOCUSABLE) {
            focusableInTouchMode = false;
            if (focused) {
                clearFocus();
            }
        }
    }

    public final boolean isFocusableInTouchMode() { return focusableInTouchMode; }

    public void setFocusableInTouchMode(boolean focusableInTouchMode) {
        this.focusableInTouchMode = focusableInTouchMode;
        if (focusableInTouchMode) {
            focusable = FOCUSABLE;
        }
    }

    public void setDefaultFocusHighlightEnabled(boolean enabled) { focusHighlight = enabled; }
    public void setFocusedByDefault(boolean focusedByDefault) {}
    public boolean isInTouchMode() { return ShadowUi.INSTANCE.getTouchMode(); }

    /** Whether focus may come here now: not while hidden, nor inside a group that keeps it from its views. */
    final boolean canTakeFocus() {
        if (!isFocusable() || !enabled || !isShown() || isInTouchMode() && !focusableInTouchMode) {
            return false;
        }
        for (ViewParent at = parent; at instanceof ViewGroup; at = ((View) at).parent) {
            if (((ViewGroup) at).getDescendantFocusability() == ViewGroup.FOCUS_BLOCK_DESCENDANTS) {
                return false;
            }
        }
        return true;
    }

    public final boolean requestFocus() { return requestFocus(FOCUS_DOWN); }
    public final boolean requestFocus(int direction) { return requestFocus(direction, null); }

    public boolean requestFocus(int direction, Rect previouslyFocusedRect) {
        if (!canTakeFocus()) {
            return false;
        }
        if (!focused) {
            View root = getRootView();
            View old = root.findFocus();
            focused = true;
            if (old != null && old != this) {
                old.focused = false;
                old.onFocusChanged(false, direction, null);
            }
            if (parent != null) {
                parent.requestChildFocus(this, this);
            }
            onFocusChanged(true, direction, previouslyFocusedRect);
        }
        return true;
    }

    public final boolean requestFocusFromTouch() { return requestFocus(FOCUS_DOWN); }

    public void clearFocus() {
        View holder = findFocus();
        if (holder != null) {
            holder.focused = false;
            holder.onFocusChanged(false, FOCUS_DOWN, null);
        }
    }

    protected void onFocusChanged(boolean gainFocus, int direction, Rect previouslyFocusedRect) {
        if (!gainFocus) {
            pressed = false;
        }
        refreshDrawableState();
        if (focusChangeListener != null) {
            focusChangeListener.onFocusChange(this, gainFocus);
        }
    }

    public boolean isFocused() { return focused; }
    public boolean hasFocus() { return focused; }
    public boolean hasFocusable() { return isFocusable() && isShown(); }
    public View findFocus() { return focused ? this : null; }

    public View focusSearch(int direction) { return FocusSearch.next(getRootView(), this, direction); }

    public int getNextFocusUpId() { return nextFocusUpId; }
    public void setNextFocusUpId(int id) { nextFocusUpId = id; }
    public int getNextFocusDownId() { return nextFocusDownId; }
    public void setNextFocusDownId(int id) { nextFocusDownId = id; }
    public int getNextFocusLeftId() { return nextFocusLeftId; }
    public void setNextFocusLeftId(int id) { nextFocusLeftId = id; }
    public int getNextFocusRightId() { return nextFocusRightId; }
    public void setNextFocusRightId(int id) { nextFocusRightId = id; }
    public int getNextFocusForwardId() { return nextFocusForwardId; }
    public void setNextFocusForwardId(int id) { nextFocusForwardId = id; }

    int nextFocusId(int direction) {
        switch (direction) {
            case FOCUS_UP: return nextFocusUpId;
            case FOCUS_DOWN: return nextFocusDownId;
            case FOCUS_LEFT: return nextFocusLeftId;
            case FOCUS_RIGHT: return nextFocusRightId;
            case FOCUS_FORWARD: return nextFocusForwardId;
            default: return NO_ID;
        }
    }

    // ---- the tree ----

    @SuppressWarnings("unchecked")
    public final <T extends View> T findViewById(int targetId) {
        return targetId == NO_ID ? null : (T) findViewTraversal(targetId);
    }

    protected View findViewTraversal(int targetId) { return id == targetId ? this : null; }

    public final <T extends View> T requireViewById(int targetId) {
        T found = findViewById(targetId);
        if (found == null) {
            throw new IllegalArgumentException("ID does not reference a View inside this View");
        }
        return found;
    }

    @SuppressWarnings("unchecked")
    public final <T extends View> T findViewWithTag(Object wanted) { return wanted == null ? null : (T) findTagged(wanted); }

    protected View findTagged(Object wanted) { return wanted.equals(tag) ? this : null; }
    public final ViewParent getParent() { return parent; }

    /** Kept from the pinned stub; Android sets it when the view is added. */
    public void setParent(ViewParent parent) { this.parent = parent; }

    public View getRootView() {
        View current = this;
        while (current.parent instanceof View) {
            current = (View) current.parent;
        }
        return current;
    }

    public ViewGroup.LayoutParams getLayoutParams() { return mLayoutParams; }

    public void setLayoutParams(ViewGroup.LayoutParams params) {
        mLayoutParams = params;
        requestLayout();
    }

    public ViewTreeObserver getViewTreeObserver() { return getRootView().viewTreeObserver; }
    public boolean isAttachedToWindow() { return attached; }
    public Display getDisplay() { return new Display(); }
    public android.os.IBinder getWindowToken() { return attached ? WINDOW_TOKEN : null; }
    public android.os.IBinder getApplicationWindowToken() { return getWindowToken(); }
    private static final android.os.IBinder WINDOW_TOKEN = new android.os.Binder();
    protected void onAttachedToWindow() {}
    protected void onDetachedFromWindow() {}

    /** Told by the window (or the parent) that the view is on screen from now on, or no longer. */
    void dispatchAttached(boolean nowAttached) {
        if (attached == nowAttached) {
            return;
        }
        attached = nowAttached;
        if (nowAttached) {
            onAttachedToWindow();
        } else {
            onDetachedFromWindow();
        }
        if (attachListeners != null) {
            for (OnAttachStateChangeListener listener : new ArrayList<>(attachListeners)) {
                if (nowAttached) {
                    listener.onViewAttachedToWindow(this);
                } else {
                    listener.onViewDetachedFromWindow(this);
                }
            }
        }
    }

    /** Desktop: the host shows ({@code true}) or drops a whole window. */
    public final void setDesktopAttached(boolean shown) { dispatchAttached(shown); }

    protected void onWindowVisibilityChanged(int visibility) {}
    protected void onVisibilityChanged(View changedView, int visibility) {}
    public void onWindowFocusChanged(boolean hasWindowFocus) {}
    public boolean hasWindowFocus() { return attached; }
    public int getWindowVisibility() { return attached ? VISIBLE : GONE; }

    // ---- work on the main thread ----

    public Handler getHandler() {
        Handler existing = handlerRef.get();
        if (existing != null) {
            return existing;
        }
        Handler created = new Handler();
        return handlerRef.compareAndSet(null, created) ? created : handlerRef.get();
    }

    public boolean post(Runnable action) { return action != null && getHandler().post(action); }

    public boolean postDelayed(Runnable action, long delayMillis) {
        return action != null && getHandler().postDelayed(action, delayMillis);
    }

    public void postOnAnimation(Runnable action) { postDelayed(action, 16L); }
    public void postOnAnimationDelayed(Runnable action, long delayMillis) { postDelayed(action, delayMillis); }

    public boolean removeCallbacks(Runnable action) {
        Handler existing = handlerRef.get();
        if (action != null && existing != null) {
            existing.removeCallbacks(action);
        }
        return true;
    }

    public void invalidate() { ShadowUi.INSTANCE.bump(); }
    public void invalidate(int l, int t, int r, int b) { invalidate(); }
    public void postInvalidate() { invalidate(); }
    public void postInvalidateDelayed(long delayMilliseconds) { postDelayed(this::invalidate, delayMilliseconds); }
    public void postInvalidateOnAnimation() { invalidate(); }

    // ---- animation ----

    public ViewPropertyAnimator animate() {
        if (propertyAnimator == null) {
            propertyAnimator = new ViewPropertyAnimator(this);
        }
        return propertyAnimator;
    }

    public Animation getAnimation() { return animation; }

    public void startAnimation(Animation animation) {
        animation.setStartTime(Animation.START_ON_FIRST_FRAME);
        setAnimation(animation);
    }

    public void setAnimation(Animation animation) {
        if (this.animation != null && this.animation != animation) {
            this.animation.detach();
        }
        this.animation = animation;
        if (animation != null) {
            animation.attach(this);
        }
        invalidate();
    }

    public void clearAnimation() { setAnimation(null); }

    // ---- scrolling ----

    public final int getScrollX() { return scrollX; }
    public final int getScrollY() { return scrollY; }
    public void setScrollX(int value) { scrollTo(value, scrollY); }
    public void setScrollY(int value) { scrollTo(scrollX, value); }

    public void scrollTo(int x, int y) {
        if (scrollX == x && scrollY == y) {
            return;
        }
        int oldX = scrollX;
        int oldY = scrollY;
        scrollX = x;
        scrollY = y;
        onScrollChanged(x, y, oldX, oldY);
        if (verticalScrollBarEnabled || horizontalScrollBarEnabled) {
            lastScrolled = System.currentTimeMillis();
            postDelayed(this::invalidate, SCROLL_BAR_MILLIS + 20);
        }
        invalidate();
    }

    public void scrollBy(int x, int y) { scrollTo(scrollX + x, scrollY + y); }

    protected void onScrollChanged(int l, int t, int oldl, int oldt) {
        if (scrollListener != null) {
            scrollListener.onScrollChange(this, l, t, oldl, oldt);
        }
    }

    public boolean canScrollVertically(int direction) {
        int range = computeVerticalScrollRange() - computeVerticalScrollExtent();
        return range > 0 && (direction < 0 ? scrollY > 0 : scrollY < range);
    }

    public boolean canScrollHorizontally(int direction) {
        int range = computeHorizontalScrollRange() - computeHorizontalScrollExtent();
        return range > 0 && (direction < 0 ? scrollX > 0 : scrollX < range);
    }

    protected int computeVerticalScrollRange() { return getHeight(); }
    protected int computeVerticalScrollExtent() { return getHeight(); }
    protected int computeVerticalScrollOffset() { return scrollY; }
    protected int computeHorizontalScrollRange() { return getWidth(); }
    protected int computeHorizontalScrollExtent() { return getWidth(); }
    protected int computeHorizontalScrollOffset() { return scrollX; }

    /** The mouse wheel over this view: how far it moved, in pixels. Answers whether anything scrolled. */
    public boolean onDesktopScroll(int dx, int dy) { return false; }

    /** The viewer typed or pasted this while the view has the focus. Answers whether it was used. */
    public boolean onDesktopText(String typed) { return false; }

    /** Asked before the views inside this one: a bottom sheet opens before its content scrolls. */
    public boolean onDesktopScrollFirst(int dx, int dy) { return false; }

    public void setVerticalScrollBarEnabled(boolean enabled) { verticalScrollBarEnabled = enabled; }
    public boolean isVerticalScrollBarEnabled() { return verticalScrollBarEnabled; }
    public void setHorizontalScrollBarEnabled(boolean enabled) { horizontalScrollBarEnabled = enabled; }
    public boolean isHorizontalScrollBarEnabled() { return horizontalScrollBarEnabled; }
    public void setScrollbarFadingEnabled(boolean fadeScrollbars) {}
    public void setScrollBarStyle(int style) {}
    public void setScrollBarSize(int size) {}
    public void setNestedScrollingEnabled(boolean enabled) {}
    public void setScrollContainer(boolean isScrollContainer) {}

    // ---- measuring and laying out ----

    public final int getLeft() { return left; }
    public final int getTop() { return top; }
    public final int getRight() { return right; }
    public final int getBottom() { return bottom; }
    public final int getWidth() { return right - left; }
    public final int getHeight() { return bottom - top; }
    public final void setLeft(int value) { move(value, top, right, bottom); }
    public final void setTop(int value) { move(left, value, right, bottom); }
    public final void setRight(int value) { move(left, top, value, bottom); }
    public final void setBottom(int value) { move(left, top, right, value); }

    private void move(int l, int t, int r, int b) {
        left = l;
        top = t;
        right = r;
        bottom = b;
        invalidate();
    }

    public void offsetTopAndBottom(int offset) { move(left, top + offset, right, bottom + offset); }
    public void offsetLeftAndRight(int offset) { move(left + offset, top, right + offset, bottom); }

    public void getLocationInWindow(int[] location) {
        float[] point = {0f, 0f};
        mapToRoot(point);
        location[0] = Math.round(point[0]);
        location[1] = Math.round(point[1]);
    }

    public void getLocationOnScreen(int[] location) {
        getLocationInWindow(location);
        View root = getRootView();
        location[0] += root.windowLeft;
        location[1] += root.windowTop;
    }

    /** For a window's root: where the window is on the screen. */
    final void setWindowPosition(int x, int y) {
        windowLeft = x;
        windowTop = y;
    }

    /** Turns a point of this view into one of its window. */
    final void mapToRoot(float[] point) {
        View current = this;
        while (current.parent instanceof View) {
            current.toParent().mapPoints(point);
            current = (View) current.parent;
            point[0] -= current.scrollX;
            point[1] -= current.scrollY;
        }
    }

    public final boolean getLocalVisibleRect(Rect r) {
        r.set(0, 0, getWidth(), getHeight());
        return isShown();
    }

    public final boolean getGlobalVisibleRect(Rect r) {
        int[] at = new int[2];
        getLocationInWindow(at);
        r.set(at[0], at[1], at[0] + getWidth(), at[1] + getHeight());
        View current = this;
        while (current.parent instanceof View) {
            current = (View) current.parent;
            int[] outer = new int[2];
            current.getLocationInWindow(outer);
            if (!r.intersect(outer[0], outer[1], outer[0] + current.getWidth(), outer[1] + current.getHeight())) {
                return false;
            }
        }
        return isShown();
    }

    public void getHitRect(Rect outRect) {
        RectF box = new RectF(0f, 0f, getWidth(), getHeight());
        float[] corners = {box.left, box.top, box.right, box.bottom};
        toParent().mapPoints(corners);
        outRect.set((int) corners[0], (int) corners[1], (int) corners[2], (int) corners[3]);
    }

    public void getDrawingRect(Rect outRect) {
        outRect.set(scrollX, scrollY, scrollX + getWidth(), scrollY + getHeight());
    }

    public void getFocusedRect(Rect r) { getDrawingRect(r); }

    public void requestLayout() {
        layoutRequested = true;
        if (parent != null && !parent.isLayoutRequested()) {
            parent.requestLayout();
        }
        invalidate();
    }

    public void forceLayout() { layoutRequested = true; }
    public boolean isLaidOut() { return laidOut; }
    public boolean isLayoutRequested() { return layoutRequested; }

    public final void measure(int widthMeasureSpec, int heightMeasureSpec) {
        if (layoutRequested || widthMeasureSpec != lastWidthSpec || heightMeasureSpec != lastHeightSpec) {
            onMeasure(widthMeasureSpec, heightMeasureSpec);
            lastWidthSpec = widthMeasureSpec;
            lastHeightSpec = heightMeasureSpec;
        }
    }

    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        setMeasuredDimension(
            getDefaultSize(getSuggestedMinimumWidth(), widthMeasureSpec),
            getDefaultSize(getSuggestedMinimumHeight(), heightMeasureSpec));
    }

    protected final void setMeasuredDimension(int measuredWidth, int measuredHeight) {
        this.measuredWidth = measuredWidth;
        this.measuredHeight = measuredHeight;
    }

    public final int getMeasuredWidth() { return measuredWidth & MEASURED_SIZE_MASK; }
    public final int getMeasuredHeight() { return measuredHeight & MEASURED_SIZE_MASK; }
    public final int getMeasuredWidthAndState() { return measuredWidth; }
    public final int getMeasuredHeightAndState() { return measuredHeight; }

    public final int getMeasuredState() {
        return measuredWidth & MEASURED_STATE_MASK | (measuredHeight & MEASURED_STATE_MASK) >> 16;
    }

    public static int combineMeasuredStates(int current, int added) { return current | added; }

    public static int getDefaultSize(int size, int measureSpec) {
        return MeasureSpec.getMode(measureSpec) == MeasureSpec.UNSPECIFIED ? size : MeasureSpec.getSize(measureSpec);
    }

    public static int resolveSize(int size, int measureSpec) {
        return resolveSizeAndState(size, measureSpec, 0) & MEASURED_SIZE_MASK;
    }

    public static int resolveSizeAndState(int size, int measureSpec, int childMeasuredState) {
        int specSize = MeasureSpec.getSize(measureSpec);
        int result;
        switch (MeasureSpec.getMode(measureSpec)) {
            case MeasureSpec.AT_MOST:
                result = specSize < size ? specSize | MEASURED_STATE_TOO_SMALL : size;
                break;
            case MeasureSpec.EXACTLY:
                result = specSize;
                break;
            default:
                result = size;
        }
        return result | (childMeasuredState & MEASURED_STATE_MASK);
    }

    /** Where the first line of text stands, from the top, or -1 for a view without text. */
    public int getBaseline() { return -1; }

    protected int getSuggestedMinimumWidth() {
        return background == null ? minWidth : Math.max(minWidth, background.getMinimumWidth());
    }

    protected int getSuggestedMinimumHeight() {
        return background == null ? minHeight : Math.max(minHeight, background.getMinimumHeight());
    }

    public void layout(int l, int t, int r, int b) {
        int oldLeft = left;
        int oldTop = top;
        int oldRight = right;
        int oldBottom = bottom;
        boolean changed = l != left || t != top || r != right || b != bottom;
        left = l;
        top = t;
        right = r;
        bottom = b;
        if (r - l != oldRight - oldLeft || b - t != oldBottom - oldTop) {
            onSizeChanged(r - l, b - t, oldRight - oldLeft, oldBottom - oldTop);
        }
        if (changed || layoutRequested) {
            onLayout(changed, l, t, r, b);
            layoutRequested = false;
            laidOut = true;
            if (layoutListeners != null) {
                for (OnLayoutChangeListener listener : new ArrayList<>(layoutListeners)) {
                    listener.onLayoutChange(this, l, t, r, b, oldLeft, oldTop, oldRight, oldBottom);
                }
            }
        }
    }

    protected void onLayout(boolean changed, int left, int top, int right, int bottom) {}
    protected void onFinishInflate() {}

    /** Desktop: the inflater has added every view of the layout inside this one. */
    final void finishInflate() { onFinishInflate(); }

    protected void onSizeChanged(int w, int h, int oldw, int oldh) {}

    // ---- window insets: a desktop window has no bars and no on-screen keyboard ----

    public void setOnApplyWindowInsetsListener(OnApplyWindowInsetsListener listener) { insetsListener = listener; }

    public WindowInsets dispatchApplyWindowInsets(WindowInsets insets) {
        return insetsListener != null ? insetsListener.onApplyWindowInsets(this, insets) : onApplyWindowInsets(insets);
    }

    public WindowInsets onApplyWindowInsets(WindowInsets insets) { return insets; }
    public WindowInsets getRootWindowInsets() { return WindowInsets.CONSUMED; }
    public void requestApplyInsets() { post(() -> dispatchApplyWindowInsets(WindowInsets.CONSUMED)); }

    // ---- drawing ----

    public void setWillNotDraw(boolean willNotDraw) { this.willNotDraw = willNotDraw; }
    public boolean willNotDraw() { return willNotDraw; }

    public void draw(Canvas canvas) {
        drawBackground(canvas);
        int saved = canvas.save();
        if (scrollX != 0 || scrollY != 0) {
            canvas.translate(-scrollX, -scrollY);
        }
        if (!willNotDraw) {
            onDraw(canvas);
        }
        dispatchDraw(canvas);
        canvas.restoreToCount(saved);
        onDrawForeground(canvas);
    }

    private void drawBackground(Canvas canvas) {
        if (background != null) {
            background.setBounds(0, 0, getWidth(), getHeight());
            background.draw(canvas);
        }
    }

    protected void onDraw(Canvas canvas) {}
    protected void dispatchDraw(Canvas canvas) {}

    public void onDrawForeground(Canvas canvas) {
        if (foreground != null) {
            foreground.setBounds(0, 0, getWidth(), getHeight());
            foreground.draw(canvas);
        }
        if (focused && focusHighlight && !isInTouchMode() && !showsFocusItself()) {
            Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
            paint.setColor(DesktopTheme.RIPPLE);
            canvas.drawPath(outline(), paint);
        }
        drawScrollBars(canvas);
    }

    /** Whether the background already looks different with focus, so Android adds no highlight. */
    protected boolean showsFocusItself() {
        return background instanceof RippleDrawable || background instanceof StateListDrawable;
    }

    private void drawScrollBars(Canvas canvas) {
        if (System.currentTimeMillis() - lastScrolled > SCROLL_BAR_MILLIS) {
            return;
        }
        float density = getResources().getDisplayMetrics().density;
        float thickness = 4f * density;
        Paint paint = new Paint();
        paint.setColor(0x80FFFFFF);
        int range = computeVerticalScrollRange();
        if (verticalScrollBarEnabled && range > getHeight()) {
            float length = Math.max(24f * density, (float) getHeight() * getHeight() / range);
            float at = (getHeight() - length) * scrollY / (range - getHeight());
            canvas.drawRect(getWidth() - thickness, at, getWidth(), at + length, paint);
        }
        int wide = computeHorizontalScrollRange();
        if (horizontalScrollBarEnabled && wide > getWidth()) {
            float length = Math.max(24f * density, (float) getWidth() * getWidth() / wide);
            float at = (getWidth() - length) * scrollX / (wide - getWidth());
            canvas.drawRect(at, getHeight() - thickness, at + length, getHeight(), paint);
        }
    }

    public void bringToFront() {
        if (parent instanceof ViewGroup) {
            ((ViewGroup) parent).bringChildToFront(this);
        }
    }

    public static int generateViewId() {
        return NEXT_GENERATED_ID.getAndUpdate(id -> id >= 0x00FFFFFF ? 1 : id + 1);
    }

    public static View inflate(Context context, int resource, ViewGroup root) {
        return LayoutInflater.from(context).inflate(resource, root);
    }
}
