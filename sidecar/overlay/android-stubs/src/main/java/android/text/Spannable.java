package android.text;

@android.annotation.Implemented
public interface Spannable extends Spanned {
    void setSpan(Object what, int start, int end, int flags);

    void removeSpan(Object what);

    /** Makes text that can take spans out of any text. */
    class Factory {
        private static final Factory INSTANCE = new Factory();

        public static Factory getInstance() { return INSTANCE; }

        public Spannable newSpannable(CharSequence source) { return new SpannableString(source); }
    }
}
