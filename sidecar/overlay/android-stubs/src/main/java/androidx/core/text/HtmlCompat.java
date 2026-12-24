package androidx.core.text;

import android.text.Html;
import android.text.Spanned;

@android.annotation.Implemented
public final class HtmlCompat {
    public static final int FROM_HTML_MODE_LEGACY = 0;
    public static final int FROM_HTML_MODE_COMPACT = 63;

    private HtmlCompat() {}

    public static Spanned fromHtml(String source, int flags) { return Html.fromHtml(source, flags); }
}
