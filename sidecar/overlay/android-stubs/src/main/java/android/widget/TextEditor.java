package android.widget;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.graphics.Canvas;
import android.graphics.DesktopTextLayout;
import android.graphics.Paint;
import android.os.DesktopMainThread;
import android.os.SystemClock;
import android.text.method.PasswordTransformationMethod;
import android.view.KeyEvent;
import android.view.MotionEvent;
import java.util.ArrayDeque;
import java.util.Deque;

/**
 * Typing with a keyboard and a mouse in an {@link EditText}: the cursor, the selection, copy and paste,
 * undo, and which part of a long text is seen. Desktop only: on Android the keyboard app does most of
 * it. Main thread only, as every view.
 */
final class TextEditor {
    private static final int MOST_UNDO = 100;
    private static final long DOUBLE_CLICK_MILLIS = 350L;
    private static final long BLINK_MILLIS = 530L;

    /** The text and cursor before a change. */
    private static final class Before {
        final String text;
        final int cursor;

        Before(String text, int cursor) {
            this.text = text;
            this.cursor = cursor;
        }
    }

    private final EditText field;
    /** Where a selection began, and the cursor, which is its other end. */
    private int anchor = 0;
    private int cursor = 0;
    private int hiddenLeft = 0;
    private int hiddenTop = 0;
    private final Deque<Before> undo = new ArrayDeque<>();
    private long lastPress = 0L;
    private boolean selecting = false;
    private long shownSince = 0L;
    private boolean blinking = false;

    TextEditor(EditText field) {
        this.field = field;
    }

    int start() { return Math.min(anchor, cursor); }
    int end() { return Math.max(anchor, cursor); }
    int hiddenLeft() { return hiddenLeft; }
    int hiddenTop() { return hiddenTop; }
    private int length() { return field.getText().length(); }

    void select(int from, int to) {
        anchor = Math.max(0, Math.min(from, length()));
        cursor = Math.max(0, Math.min(to, length()));
        shownSince = SystemClock.uptimeMillis();
        field.invalidate();
    }

    /** The text is another one now. */
    void keepInside() {
        int length = length();
        anchor = Math.min(anchor, length);
        cursor = Math.min(cursor, length);
    }

    // ---- changing the text ----

    /** Puts {@code typed} in the place of the selection. */
    void insert(String typed) {
        String clean = field.isMultiLine() ? typed.replace("\r\n", "\n") : typed.replaceAll("[\\r\\n]+", " ");
        replace(start(), end(), clean);
    }

    private void replace(int from, int to, String with) {
        String old = field.getText().toString();
        if (from == to && with.isEmpty()) {
            return;
        }
        undo.push(new Before(old, cursor));
        if (undo.size() > MOST_UNDO) {
            undo.removeLast();
        }
        field.changeFromKeyboard(old.substring(0, from) + with + old.substring(to));
        int now = length();
        int after = Math.max(0, Math.min(now, now - (old.length() - to)));
        select(after, after);
    }

    private void undo() {
        Before before = undo.poll();
        if (before != null) {
            field.changeFromKeyboard(before.text);
            select(before.cursor, before.cursor);
        }
    }

    private boolean copy() {
        boolean secret = field.getTransformationMethod() instanceof PasswordTransformationMethod;
        if (start() == end() || secret) {
            return false;
        }
        new ClipboardManager().setPrimaryClip(ClipData.newPlainText("text", field.getText().toString().substring(start(), end())));
        return true;
    }

    // ---- keys ----

    boolean onKeyDown(int code, KeyEvent event) {
        if (event.isCtrlPressed() && onCommand(code)) {
            return true;
        }
        switch (code) {
            case KeyEvent.KEYCODE_DEL:
                erase(event.isCtrlPressed() ? wordStart(cursor) : before(cursor), cursor);
                return true;
            case KeyEvent.KEYCODE_FORWARD_DEL:
                erase(cursor, event.isCtrlPressed() ? wordEnd(cursor) : after(cursor));
                return true;
            case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER:
                return onEnter();
            default:
                int target = targetOf(code, event.isCtrlPressed());
                if (target < 0) {
                    return false;
                }
                select(event.isShiftPressed() ? anchor : target, target);
                return true;
        }
    }

    private boolean onCommand(int code) {
        switch (code) {
            case KeyEvent.KEYCODE_A: select(0, length()); return true;
            case KeyEvent.KEYCODE_C: copy(); return true;
            case KeyEvent.KEYCODE_X:
                if (copy()) {
                    erase(start(), end());
                }
                return true;
            case KeyEvent.KEYCODE_Z: undo(); return true;
            default: return false;
        }
    }

    private void erase(int from, int to) {
        if (start() != end()) {
            replace(start(), end(), "");
        } else {
            replace(from, to, "");
        }
    }

    private boolean onEnter() {
        if (field.isMultiLine()) {
            insert("\n");
            return true;
        }
        return field.onEnter();
    }

    /** Where a movement key puts the cursor; -1 when it does not move it, so that the focus may move. */
    private int targetOf(int code, boolean byWord) {
        switch (code) {
            case KeyEvent.KEYCODE_DPAD_LEFT: return byWord ? wordStart(cursor) : before(cursor);
            case KeyEvent.KEYCODE_DPAD_RIGHT: return byWord ? wordEnd(cursor) : after(cursor);
            case KeyEvent.KEYCODE_MOVE_HOME: return byWord ? 0 : lineEdge(0f);
            case KeyEvent.KEYCODE_MOVE_END: return byWord ? length() : lineEdge(Float.MAX_VALUE);
            case KeyEvent.KEYCODE_DPAD_UP: return otherLine(-1);
            case KeyEvent.KEYCODE_DPAD_DOWN: return otherLine(1);
            default: return -1;
        }
    }

    private int lineEdge(float x) {
        DesktopTextLayout lines = field.lines();
        return Math.min(length(), lines.getOffsetAt(x, middleOf(lines, lines.getLineOf(cursor))));
    }

    private int otherLine(int by) {
        DesktopTextLayout lines = field.lines();
        int line = lines.getLineOf(cursor) + by;
        if (line < 0 || line >= lines.getLineCount() || length() == 0) {
            return -1;
        }
        return Math.min(length(), lines.getOffsetAt(lines.getCaretX(cursor), middleOf(lines, line)));
    }

    private static float middleOf(DesktopTextLayout lines, int line) {
        return (lines.getLineTop(line) + bottomOf(lines, line)) / 2f;
    }

    private static int bottomOf(DesktopTextLayout lines, int line) {
        return line + 1 < lines.getLineCount() ? lines.getLineTop(line + 1) : lines.getHeight();
    }

    /** One character back, where an emoji of two halves is one. */
    private int before(int at) { return at <= 0 ? 0 : field.getText().toString().offsetByCodePoints(at, -1); }
    private int after(int at) { return at >= length() ? length() : field.getText().toString().offsetByCodePoints(at, 1); }

    private int wordStart(int from) {
        String text = field.getText().toString();
        int at = from;
        while (at > 0 && !Character.isLetterOrDigit(text.charAt(at - 1))) {
            at--;
        }
        while (at > 0 && Character.isLetterOrDigit(text.charAt(at - 1))) {
            at--;
        }
        return at;
    }

    private int wordEnd(int from) {
        String text = field.getText().toString();
        int at = from;
        while (at < text.length() && !Character.isLetterOrDigit(text.charAt(at))) {
            at++;
        }
        while (at < text.length() && Character.isLetterOrDigit(text.charAt(at))) {
            at++;
        }
        return at;
    }

    // ---- mouse ----

    /** Sets the cursor where the mouse goes down and selects while it is dragged. */
    void onTouch(MotionEvent event, float x, float y) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                press(offsetAt(x, y));
                break;
            case MotionEvent.ACTION_MOVE:
                if (selecting) {
                    select(anchor, offsetAt(x, y));
                }
                break;
            default:
                selecting = false;
        }
    }

    private void press(int at) {
        long now = SystemClock.uptimeMillis();
        boolean again = now - lastPress < DOUBLE_CLICK_MILLIS && at == cursor;
        lastPress = now;
        selecting = field.isFocused();
        if (again) {
            select(wordStart(at), wordEnd(wordStart(at)));
        } else {
            select(at, at);
        }
    }

    private int offsetAt(float x, float y) {
        return length() == 0 ? 0 : Math.max(0, Math.min(length(), field.lines().getOffsetAt(x + hiddenLeft, y + hiddenTop)));
    }

    // ---- showing ----

    /** Moves the seen part so that the cursor is in it. */
    void follow(int width, int height) {
        DesktopTextLayout lines = field.lines();
        if (length() == 0) {
            hiddenLeft = 0;
            hiddenTop = 0;
            return;
        }
        int wide = Math.round(field.cursorWidth());
        int x = Math.round(lines.getCaretX(cursor));
        int line = lines.getLineOf(cursor);
        if (field.isFocused()) {
            hiddenLeft = Math.max(Math.min(hiddenLeft, x), x + wide - width);
            hiddenTop = Math.max(Math.min(hiddenTop, lines.getLineTop(line)), bottomOf(lines, line) - height);
        }
        hiddenLeft = Math.max(0, Math.min(hiddenLeft, lines.getWidth() + wide - width));
        hiddenTop = Math.max(0, Math.min(hiddenTop, lines.getHeight() - height));
    }

    /** The colour behind what is selected, line by line. */
    void drawSelection(Canvas canvas, Paint paint) {
        if (start() == end()) {
            return;
        }
        DesktopTextLayout lines = field.lines();
        int first = lines.getLineOf(start());
        int last = lines.getLineOf(end());
        for (int line = first; line <= last; line++) {
            float middle = middleOf(lines, line);
            float left = lines.getCaretX(line == first ? start() : lines.getOffsetAt(0f, middle));
            float right = lines.getCaretX(line == last ? end() : lines.getOffsetAt(Float.MAX_VALUE, middle));
            canvas.drawRect(Math.min(left, right), lines.getLineTop(line), Math.max(left, right), bottomOf(lines, line), paint);
        }
    }

    void drawCursor(Canvas canvas, Paint paint, float emptyX) {
        blink();
        long shown = SystemClock.uptimeMillis() - shownSince;
        if (start() != end() || shown / BLINK_MILLIS % 2 == 1) {
            return;
        }
        DesktopTextLayout lines = field.lines();
        int line = length() == 0 ? 0 : lines.getLineOf(cursor);
        float x = length() == 0 ? emptyX : lines.getCaretX(cursor);
        canvas.drawRect(x, lines.getLineTop(line), x + field.cursorWidth(), bottomOf(lines, line), paint);
    }

    /** Has the field drawn again when the cursor appears or disappears, as long as it has the focus. */
    private void blink() {
        if (blinking) {
            return;
        }
        blinking = true;
        DesktopMainThread.postDelayed(() -> {
            blinking = false;
            if (field.isFocused() && field.isShown()) {
                field.invalidate();
            }
        }, BLINK_MILLIS);
    }
}
