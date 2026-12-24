package android.text;

import java.util.Locale;

/** Decides what may be typed. */
@android.annotation.Implemented
public interface InputFilter {
    CharSequence filter(CharSequence source, int start, int end, Spanned dest, int dstart, int dend);

    class LengthFilter implements InputFilter {
        private final int max;

        public LengthFilter(int max) {
            this.max = max;
        }

        public int getMax() { return max; }

        @Override
        public CharSequence filter(CharSequence source, int start, int end, Spanned dest, int dstart, int dend) {
            int keep = max - (dest.length() - (dend - dstart));
            if (keep <= 0) {
                return "";
            }
            return keep >= end - start ? null : source.subSequence(start, start + keep);
        }
    }

    class AllCaps implements InputFilter {
        @Override
        public CharSequence filter(CharSequence source, int start, int end, Spanned dest, int dstart, int dend) {
            return source.subSequence(start, end).toString().toUpperCase(Locale.getDefault());
        }
    }
}
