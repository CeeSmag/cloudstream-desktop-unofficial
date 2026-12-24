package android.text;

import java.util.Iterator;

@android.annotation.Implemented
public class TextUtils {
    /** Where a text that does not fit is cut. */
    public enum TruncateAt { START, MIDDLE, END, MARQUEE, END_SMALL }

    private TextUtils() {}

    public static boolean isEmpty(CharSequence str) { return str == null || str.length() == 0; }

    public static boolean equals(CharSequence a, CharSequence b) {
        return a == b || a != null && b != null && a.toString().contentEquals(b);
    }

    public static String join(CharSequence delimiter, Object[] tokens) {
        return join(delimiter, java.util.Arrays.asList(tokens));
    }

    public static String join(CharSequence delimiter, Iterable tokens) {
        StringBuilder joined = new StringBuilder();
        for (Iterator<?> it = tokens.iterator(); it.hasNext();) {
            joined.append(it.next());
            if (it.hasNext()) {
                joined.append(delimiter);
            }
        }
        return joined.toString();
    }

    public static boolean isDigitsOnly(CharSequence str) {
        return str.chars().allMatch(Character::isDigit);
    }

    public static int getTrimmedLength(CharSequence s) { return s.toString().trim().length(); }

    public static CharSequence concat(CharSequence... text) {
        SpannableStringBuilder all = new SpannableStringBuilder();
        for (CharSequence part : text) {
            all.append(part != null ? part : "");
        }
        return all;
    }

    public static String htmlEncode(String s) {
        return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")
            .replace("'", "&#39;");
    }

    public static String[] split(String text, String expression) {
        return text.isEmpty() ? new String[0] : text.split(expression, -1);
    }
}
