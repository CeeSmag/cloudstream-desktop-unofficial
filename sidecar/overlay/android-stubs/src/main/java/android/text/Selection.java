package android.text;

/** Android's helper for the cursor of an editable text; the field itself keeps it on the desktop. */
@android.annotation.Implemented
public class Selection {
    private Selection() {}

    public static int getSelectionStart(CharSequence text) { return -1; }
    public static int getSelectionEnd(CharSequence text) { return -1; }
    public static void setSelection(Spannable text, int index) {}
    public static void setSelection(Spannable text, int start, int stop) {}
}
