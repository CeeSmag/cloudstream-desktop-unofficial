package android.text;

@android.annotation.Implemented
public interface Editable extends CharSequence, Appendable, Spannable {
    Editable append(CharSequence text);

    Editable append(CharSequence text, int start, int end);

    Editable append(char text);

    Editable replace(int st, int en, CharSequence source, int start, int end);

    Editable replace(int st, int en, CharSequence source);

    Editable insert(int where, CharSequence text, int start, int end);

    Editable insert(int where, CharSequence text);

    Editable delete(int st, int en);

    void clear();

    void clearSpans();

    default void setFilters(InputFilter[] filters) {}

    default InputFilter[] getFilters() { return new InputFilter[0]; }

    /** Makes the text an {@code EditText} keeps. */
    class Factory {
        private static final Factory INSTANCE = new Factory();

        public static Factory getInstance() { return INSTANCE; }

        public Editable newEditable(CharSequence source) { return new SpannableStringBuilder(source); }
    }
}
