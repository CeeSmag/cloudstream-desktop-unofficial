package android.widget;

import android.content.Context;
import android.content.res.DesktopTheme;
import android.graphics.Canvas;
import android.graphics.DesktopTextLayout;
import android.graphics.Paint;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.SpannableStringBuilder;
import android.util.AttributeSet;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;

/**
 * Overlay of the pinned {@code EditText} stub: a text field to type in. {@link TextEditor} has the
 * cursor and the keys; this class keeps the text, runs the filters and tells the listeners.
 */
@android.annotation.Implemented
public class EditText extends TextView {
    private static final int SELECTION = 0x663B65F5;

    /** Asked for while the constructor of {@link TextView} still runs, so it is made when first used. */
    private TextEditor editor;

    public EditText() {}

    public EditText(Context context) {
        super(context);
    }

    public EditText(Context context, Object attrs) {
        super(context, attrs);
    }

    public EditText(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public EditText(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }

    public EditText(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        super(context, attrs);
    }

    private TextEditor editor() {
        if (editor == null) {
            editor = new TextEditor(this);
        }
        return editor;
    }

    /** The app's {@code editTextStyle}: Android's {@code Widget.EditText}. */
    @Override
    protected void applyDefaultStyle(float density) {
        mText = new SpannableStringBuilder();
        setTextSize(18f);
        setGravity(Gravity.CENTER_VERTICAL);
        setBackground(DesktopTheme.editTextBackground(density));
        setFocusableInTouchMode(true);
        setClickable(true);
        setRawInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
    }

    @Override
    public Editable getText() {
        if (!(mText instanceof Editable)) {
            mText = new SpannableStringBuilder(mText);
        }
        return (Editable) mText;
    }

    @Override
    protected void textChanged() {
        editor().keepInside();
        super.textChanged();
    }

    public void setSelection(int index) { setSelection(index, index); }

    public void setSelection(int start, int stop) {
        int length = mText.length();
        if (start < 0 || stop < 0 || start > length || stop > length) {
            throw new IndexOutOfBoundsException("setSpan (" + start + " ... " + stop + ") ends beyond length " + length);
        }
        editor().select(start, stop);
    }

    public void selectAll() { setSelection(0, mText.length()); }
    public void extendSelection(int index) { setSelection(getSelectionStart(), index); }
    @Override public int getSelectionStart() { return editor().start(); }
    @Override public int getSelectionEnd() { return editor().end(); }

    // ---- typing ----

    final boolean isMultiLine() {
        return !isSingleLine() && (getInputType() & InputType.TYPE_TEXT_FLAG_MULTI_LINE) != 0;
    }

    /** Whether the viewer may type here now; plugins make fields read-only by taking the key listener. */
    private boolean takesTyping() { return isEnabled() && isFocused() && getInputType() != InputType.TYPE_NULL; }

    /** The viewer changed the text; the filters may change it further. */
    final void changeFromKeyboard(String wanted) {
        CharSequence old = mText;
        mText = new SpannableStringBuilder(filteredEdit(old, wanted));
        announce(old);
        textChanged();
    }

    /** Runs the filters over the part that changed, as Android does while typing. */
    private String filteredEdit(CharSequence old, String wanted) {
        String before = old.toString();
        int start = 0;
        int shorter = Math.min(before.length(), wanted.length());
        while (start < shorter && before.charAt(start) == wanted.charAt(start)) {
            start++;
        }
        int tail = 0;
        while (tail < shorter - start
                && before.charAt(before.length() - 1 - tail) == wanted.charAt(wanted.length() - 1 - tail)) {
            tail++;
        }
        CharSequence added = allowed(wanted.substring(start, wanted.length() - tail));
        SpannableStringBuilder current = new SpannableStringBuilder(before);
        int end = before.length() - tail;
        for (InputFilter filter : getFilters()) {
            CharSequence replaced = filter.filter(added, 0, added.length(), current, start, end);
            if (replaced != null) {
                added = replaced;
            }
        }
        return before.substring(0, start) + added + before.substring(end);
    }

    /** A number field takes the characters of numbers only, whatever the keyboard offers. */
    private CharSequence allowed(String added) {
        int type = getInputType();
        if ((type & InputType.TYPE_MASK_CLASS) != InputType.TYPE_CLASS_NUMBER) {
            return added;
        }
        StringBuilder kept = new StringBuilder();
        for (char c : added.toCharArray()) {
            boolean sign = c == '-' && (type & InputType.TYPE_NUMBER_FLAG_SIGNED) != 0;
            boolean point = c == '.' && (type & InputType.TYPE_NUMBER_FLAG_DECIMAL) != 0;
            if (Character.isDigit(c) || sign || point) {
                kept.append(c);
            }
        }
        return kept;
    }

    @Override
    public boolean onDesktopText(String typed) {
        if (!takesTyping()) {
            return false;
        }
        editor().insert(typed);
        return true;
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        return takesTyping() ? editor().onKeyDown(keyCode, event) : super.onKeyDown(keyCode, event);
    }

    /** A text field is not pressed with the keyboard. */
    @Override
    public boolean onKeyUp(int keyCode, KeyEvent event) {
        return !takesTyping() && super.onKeyUp(keyCode, event);
    }

    /** Enter in a field of one line: what the plugin asked for, else on to the next field. */
    final boolean onEnter() {
        int action = getImeOptions() & EditorInfo.IME_MASK_ACTION;
        View next = focusSearch(FOCUS_DOWN);
        if (action == EditorInfo.IME_ACTION_UNSPECIFIED) {
            action = next instanceof EditText ? EditorInfo.IME_ACTION_NEXT : EditorInfo.IME_ACTION_DONE;
        }
        if (!onEditorAction(action) && action == EditorInfo.IME_ACTION_NEXT && next != null) {
            next.requestFocus();
        }
        return true;
    }

    // ---- mouse ----

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (isEnabled() && isFocusableInTouchMode()) {
            editor().onTouch(event, event.getX() - getCompoundPaddingLeft(), event.getY() - getTotalPaddingTop());
            if (event.getActionMasked() == MotionEvent.ACTION_DOWN && isFocused() && getParent() != null) {
                // Dragging in the field that is typed in selects; anywhere else it scrolls.
                getParent().requestDisallowInterceptTouchEvent(true);
            }
        }
        return super.onTouchEvent(event);
    }

    // ---- drawing ----

    final DesktopTextLayout lines() { return linesFor(textRoom(getWidth())); }
    final float cursorWidth() { return 2f * getResources().getDisplayMetrics().density; }
    @Override protected int hiddenLeft() { return editor().hiddenLeft(); }
    @Override protected int hiddenTop() { return editor().hiddenTop(); }

    /** The cursor is what shows the focus. */
    @Override
    protected boolean showsFocusItself() { return true; }

    @Override
    protected void onDraw(Canvas canvas) {
        int width = textRoom(getWidth());
        int height = getHeight() - getCompoundPaddingTop() - getCompoundPaddingBottom();
        editor().follow(width, height);
        Paint paint = new Paint();
        if (isFocused()) {
            paint.setColor(SELECTION);
            overText(canvas, () -> editor().drawSelection(canvas, paint));
        }
        super.onDraw(canvas);
        if (takesTyping() && isCursorVisible()) {
            paint.setColor(DesktopTheme.ACCENT);
            float emptyX = (getGravity() & Gravity.HORIZONTAL_GRAVITY_MASK) == Gravity.CENTER_HORIZONTAL ? width / 2f : 0f;
            overText(canvas, () -> editor().drawCursor(canvas, paint, emptyX));
        }
    }

    /** Draws on a canvas that starts where the text does, and only where the text is seen. */
    private void overText(Canvas canvas, Runnable drawing) {
        int saved = canvas.save();
        canvas.clipRect(getCompoundPaddingLeft(), 0, getWidth() - getCompoundPaddingRight() + Math.round(cursorWidth()), getHeight());
        canvas.translate(getCompoundPaddingLeft() - hiddenLeft(), getTotalPaddingTop() - hiddenTop());
        drawing.run();
        canvas.restoreToCount(saved);
    }
}
