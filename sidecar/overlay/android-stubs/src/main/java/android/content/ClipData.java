package android.content;

/**
 * In-memory Android `ClipData` stub for plugin settings UIs. Never reads the host OS clipboard
 * silently; populated only when a plugin copies text or when the trusted host injects a Paste.
 */
@android.annotation.Stub
public class ClipData {
    public static class Item {
        private final CharSequence text;

        public Item(CharSequence text) {
            this.text = text;
        }

        public CharSequence getText() {
            return text;
        }

        public CharSequence coerceToText(Context context) {
            return text != null ? text : "";
        }
    }

    private final CharSequence label;
    private final Item item;

    private ClipData(CharSequence label, Item item) {
        this.label = label;
        this.item = item;
    }

    public static ClipData newPlainText(CharSequence label, CharSequence text) {
        return new ClipData(label, new Item(text));
    }

    public CharSequence getLabel() {
        return label;
    }

    public int getItemCount() {
        return 1;
    }

    public Item getItemAt(int index) {
        return index == 0 ? item : null;
    }
}
