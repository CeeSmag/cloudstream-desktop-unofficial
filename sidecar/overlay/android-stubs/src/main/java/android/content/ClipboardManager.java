package android.content;

import java.util.function.Consumer;

/**
 * Overlay of the pinned stub: a clipboard inside the sandbox. A plugin never reads the viewer's own
 * clipboard by itself; the app hands over its text when the viewer pastes or allows it, and only for
 * a moment, so that later text the viewer copies stays theirs.
 */
@android.annotation.Implemented
public class ClipboardManager {
    private static final long HANDED_OVER_MILLIS = 3_000L;

    /** What is on it, and until when; what the plugin copied itself stays. */
    private record Held(ClipData clip, long until) {
        boolean isOver() { return until != 0L && System.currentTimeMillis() > until; }
    }

    private static volatile Held held = null;

    /** Host hook: what a plugin copies while its settings are open, for the viewer's own clipboard. */
    public static volatile Consumer<String> copyListener = null;

    /** Host hook: a plugin looks at the clipboard and finds nothing there. */
    public static volatile Runnable wantedListener = null;

    private static ClipData there() {
        Held now = held;
        return now != null && !now.isOver() ? now.clip() : null;
    }

    private static CharSequence textOf(ClipData clip) {
        return clip != null && clip.getItemCount() > 0 ? clip.getItemAt(0).getText() : null;
    }

    private static ClipData current() {
        ClipData clip = there();
        if (clip != null) {
            return clip;
        }
        Runnable listener = wantedListener;
        if (listener != null) {
            listener.run();
        }
        return null;
    }

    public ClipData getPrimaryClip() { return current(); }

    public void setPrimaryClip(ClipData clip) {
        held = clip != null ? new Held(clip, 0L) : null;
        Consumer<String> listener = copyListener;
        CharSequence text = textOf(clip);
        if (listener != null && text != null) {
            listener.accept(text.toString());
        }
    }

    /** Android's old name for a clip of plain text. */
    public void setText(CharSequence text) { setPrimaryClip(ClipData.newPlainText("text", text)); }

    public CharSequence getText() { return textOf(current()); }

    public boolean hasText() { return getText() != null; }
    public boolean hasPrimaryClip() { return current() != null; }
    public void clearPrimaryClip() { held = null; }

    /** The text on it, looked at without {@link #wantedListener} hearing of it. */
    public static CharSequence textThere() { return textOf(there()); }

    /** The app hands over the viewer's text, or takes back whatever is there. */
    public static void setHostInjectedText(String text) {
        held = text != null
            ? new Held(ClipData.newPlainText("paste", text), System.currentTimeMillis() + HANDED_OVER_MILLIS) : null;
    }
}
