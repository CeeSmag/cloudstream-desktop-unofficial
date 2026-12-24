package android.view;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Rect;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.widget.FrameLayout;
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi;

/**
 * A dialog's or activity's window: its background, its content, and where Android's window manager
 * would put it on the screen. Overlay of the pinned stub, whose members are all kept.
 *
 * <p>The settings host calls {@link #place} and draws the window's root view.
 */
@android.annotation.Implemented
public class Window {
    public static final int FEATURE_OPTIONS_PANEL = 0;
    public static final int FEATURE_NO_TITLE = 1;
    public static final int FEATURE_PROGRESS = 2;
    public static final int FEATURE_CUSTOM_TITLE = 7;
    public static final int FEATURE_ACTION_BAR = 8;
    public static final int ID_ANDROID_CONTENT = android.R.id.content;

    /** The part of the screen's width a dialog fills at least, upright and lying (`dialog_min_width_*`). */
    private static final float MIN_WIDTH_UPRIGHT = 0.95f;
    private static final float MIN_WIDTH_LYING = 0.65f;

    private final Context context;
    private final Decor decor;
    private final FrameLayout content;
    /** The window's layout, as Android keeps it. */
    private volatile WindowManager.LayoutParams attributes = new WindowManager.LayoutParams();
    private boolean floating = false;
    private boolean closeOnTouchOutside = false;
    private boolean noTitle = false;
    private final Rect frame = new Rect();

    public Window() {
        this(null);
    }

    public Window(Context context) {
        this.context = context;
        decor = new Decor(context);
        content = new FrameLayout(context);
        content.setId(ID_ANDROID_CONTENT);
        decor.addView(content, new FrameLayout.LayoutParams(-1, -1));
    }

    /** The root of the window; its padding is what the background asks for. */
    private static final class Decor extends FrameLayout {
        /** At least this wide when the window is as wide as its content. */
        private int minWindowWidth = 0;

        Decor(Context context) {
            super(context);
        }

        void setWindowBackground(Drawable drawable) {
            setPadding(0, 0, 0, 0);
            setBackground(drawable);
        }

        @Override
        protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
            super.onMeasure(widthMeasureSpec, heightMeasureSpec);
            if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.AT_MOST && getMeasuredWidth() < minWindowWidth) {
                super.onMeasure(MeasureSpec.makeMeasureSpec(minWindowWidth, MeasureSpec.EXACTLY), heightMeasureSpec);
            }
        }
    }

    /** Desktop: a dialog's window: as large as its content, in the middle, the rest dimmed. */
    public void setFloating(boolean floating) {
        this.floating = floating;
        int size = floating ? ViewGroup.LayoutParams.WRAP_CONTENT : ViewGroup.LayoutParams.MATCH_PARENT;
        attributes.width = size;
        attributes.height = size;
        attributes.gravity = Gravity.CENTER;
        if (floating) {
            attributes.flags |= WindowManager.LayoutParams.FLAG_DIM_BEHIND;
            attributes.dimAmount = 0.6f;
        }
    }

    public final Context getContext() { return context; }
    public View getDecorView() { return decor; }
    public final View peekDecorView() { return decor; }
    /** Desktop: where a dialog puts what it is given. */
    public ViewGroup getContentParent() { return content; }
    public <T extends View> T findViewById(int id) { return decor.findViewById(id); }
    public View getCurrentFocus() { return decor.findFocus(); }

    public void setContentView(View view) { setContentView(view, null); }

    public void setContentView(View view, ViewGroup.LayoutParams params) {
        content.removeAllViews();
        if (view != null) {
            ViewParent holder = view.getParent();
            if (holder instanceof ViewGroup) {
                throw new IllegalStateException("The specified child already has a parent. "
                    + "You must call removeView() on the child's parent first.");
            }
            content.addView(view, params != null ? params
                : new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        }
    }

    public void setContentView(int layoutResID) {
        content.removeAllViews();
        LayoutInflater.from(context).inflate(layoutResID, content, true);
    }

    public void addContentView(View view, ViewGroup.LayoutParams params) { content.addView(view, params); }

    public boolean requestFeature(int featureId) {
        noTitle = noTitle || featureId == FEATURE_NO_TITLE;
        return true;
    }

    public final boolean hasFeature(int feature) { return feature == FEATURE_NO_TITLE && noTitle; }
    public void setTitle(CharSequence title) {}

    // ---- look ----

    public void setBackgroundDrawable(Drawable drawable) { decor.setWindowBackground(drawable); }

    public void setBackgroundDrawableResource(int resId) {
        setBackgroundDrawable(resId == 0 ? null : decor.getResources().getDrawable(resId, null));
    }

    public void setDimAmount(float amount) {
        attributes.dimAmount = amount;
        changed();
    }

    /** Desktop: how dark what is behind the window becomes, 0 to 1. */
    public float getDim() {
        boolean dims = (attributes.flags & WindowManager.LayoutParams.FLAG_DIM_BEHIND) != 0;
        return dims ? Math.max(0f, Math.min(1f, attributes.dimAmount)) : 0f;
    }

    public void setElevation(float elevation) { decor.setElevation(elevation); }
    public void setClipToOutline(boolean clipToOutline) { decor.setClipToOutline(clipToOutline); }
    public void setStatusBarColor(int color) {}
    public int getStatusBarColor() { return Color.BLACK; }
    public void setNavigationBarColor(int color) {}
    public int getNavigationBarColor() { return Color.BLACK; }
    public void setNavigationBarContrastEnforced(boolean enforce) {}
    public void setStatusBarContrastEnforced(boolean enforce) {}
    public void setDecorFitsSystemWindows(boolean decorFitsSystemWindows) {}
    public void setWindowAnimations(int resId) { attributes.windowAnimations = resId; }
    public void setSoftInputMode(int mode) { attributes.softInputMode = mode; }
    public void setFormat(int format) { attributes.format = format; }
    public void setType(int type) { attributes.type = type; }

    // ---- layout ----

    public void setLayout(int width, int height) {
        attributes.width = width;
        attributes.height = height;
        changed();
    }

    public void setGravity(int gravity) {
        attributes.gravity = gravity;
        changed();
    }

    public void addFlags(int flags) { setFlags(flags, flags); }
    public void clearFlags(int flags) { setFlags(0, flags); }

    public void setFlags(int flags, int mask) {
        attributes.flags = attributes.flags & ~mask | flags & mask;
        changed();
    }

    /** Kept from the pinned stub (not an Android signature). */
    public void setAttributes(Object attrs) {
        if (attrs instanceof WindowManager.LayoutParams) {
            setAttributes((WindowManager.LayoutParams) attrs);
        }
    }

    /** Android: changes the window's layout. */
    public void setAttributes(WindowManager.LayoutParams attrs) {
        if (attrs != null) {
            attributes = attrs;
            changed();
        }
    }

    /** Android: the window's current layout, never null. */
    public WindowManager.LayoutParams getAttributes() { return attributes; }

    private void changed() {
        decor.requestLayout();
        ShadowUi.INSTANCE.bump();
    }

    public void setCloseOnTouchOutside(boolean close) { closeOnTouchOutside = close; }

    /** Whether this touch, which no view took, should close the window. */
    public boolean shouldCloseOnTouch(MotionEvent event) {
        if (!closeOnTouchOutside || event.getActionMasked() != MotionEvent.ACTION_UP) {
            return false;
        }
        float slop = 16f * decor.getResources().getDisplayMetrics().density;
        return event.getX() < -slop || event.getY() < -slop
            || event.getX() > decor.getWidth() + slop || event.getY() > decor.getHeight() + slop;
    }

    /** Desktop: measures the window for this screen and puts it where its gravity says. */
    public Rect place(int screenWidth, int screenHeight) {
        WindowManager.LayoutParams lp = attributes;
        float share = screenWidth <= screenHeight ? MIN_WIDTH_UPRIGHT : MIN_WIDTH_LYING;
        decor.minWindowWidth = floating ? Math.round(screenWidth * share) : 0;
        decor.measure(rootSpec(screenWidth, lp.width), rootSpec(screenHeight, lp.height));
        int gravity = lp.gravity == Gravity.NO_GRAVITY ? Gravity.CENTER : lp.gravity;
        Rect screen = new Rect(0, 0, screenWidth, screenHeight);
        Gravity.apply(gravity, decor.getMeasuredWidth(), decor.getMeasuredHeight(), screen,
            lp.x + Math.round(lp.horizontalMargin * screenWidth), lp.y + Math.round(lp.verticalMargin * screenHeight), frame);
        keepOn(screen);
        ((View) decor).setWindowPosition(frame.left, frame.top);
        decor.layout(0, 0, decor.getMeasuredWidth(), decor.getMeasuredHeight());
        return new Rect(frame);
    }

    /** A window that would stick out is moved in, as far as it fits. */
    private void keepOn(Rect screen) {
        if ((attributes.flags & WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS) != 0) {
            return;
        }
        int inX = Math.max(Math.min(0, screen.right - frame.right), -frame.left);
        int inY = Math.max(Math.min(0, screen.bottom - frame.bottom), -frame.top);
        frame.offset(frame.width() >= screen.width() ? -frame.left : inX, frame.height() >= screen.height() ? -frame.top : inY);
    }

    private static int rootSpec(int screen, int wanted) {
        if (wanted == ViewGroup.LayoutParams.MATCH_PARENT) {
            return View.MeasureSpec.makeMeasureSpec(screen, View.MeasureSpec.EXACTLY);
        }
        if (wanted == ViewGroup.LayoutParams.WRAP_CONTENT) {
            return View.MeasureSpec.makeMeasureSpec(screen, View.MeasureSpec.AT_MOST);
        }
        return View.MeasureSpec.makeMeasureSpec(wanted, View.MeasureSpec.EXACTLY);
    }

    /** Desktop: a window that shows nothing but its content, for menus and see-through themes. */
    public void clearLook() { setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT)); }
}
