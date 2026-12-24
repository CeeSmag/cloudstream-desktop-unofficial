package android.text;

import java.lang.reflect.Array;
import java.util.ArrayList;
import java.util.List;

/** Overlay of the pinned stub: also keeps the spans, and moves them when the text around them changes. */
@android.annotation.Implemented
public class SpannableStringBuilder implements CharSequence, Editable {
    private static final class Span {
        final Object what;
        int start;
        int end;
        int flags;

        Span(Object what, int start, int end, int flags) {
            this.what = what;
            this.start = start;
            this.end = end;
            this.flags = flags;
        }
    }

    private final StringBuilder sb;
    private final List<Span> spans = new ArrayList<>();

    public SpannableStringBuilder() {
        this("");
    }

    public SpannableStringBuilder(CharSequence text) {
        CharSequence source = text != null ? text : "";
        sb = new StringBuilder(source.toString());
        copySpans(source, 0, source.length(), 0);
    }

    public SpannableStringBuilder(CharSequence text, int start, int end) {
        this(text.subSequence(start, end));
    }

    private void copySpans(CharSequence from, int start, int end, int to) {
        if (!(from instanceof Spanned)) {
            return;
        }
        Spanned source = (Spanned) from;
        for (Object span : source.getSpans(start, end, Object.class)) {
            int first = Math.max(start, source.getSpanStart(span));
            int last = Math.min(end, source.getSpanEnd(span));
            setSpan(span, first - start + to, last - start + to, source.getSpanFlags(span));
        }
    }

    @Override public int length() { return sb.length(); }
    @Override public char charAt(int index) { return sb.charAt(index); }

    @Override
    public CharSequence subSequence(int start, int end) {
        SpannableStringBuilder part = new SpannableStringBuilder(sb.substring(start, end));
        part.copySpans(this, start, end, 0);
        return part;
    }

    @Override public String toString() { return sb.toString(); }

    @Override
    public SpannableStringBuilder append(CharSequence text) {
        CharSequence added = text != null ? text : "null";
        return replace(length(), length(), added, 0, added.length());
    }

    public SpannableStringBuilder append(CharSequence text, Object what, int flags) {
        int start = length();
        append(text);
        setSpan(what, start, length(), flags);
        return this;
    }

    @Override
    public SpannableStringBuilder append(CharSequence text, int start, int end) {
        return replace(length(), length(), text, start, end);
    }

    @Override public SpannableStringBuilder append(char text) { return append(String.valueOf(text)); }

    @Override
    public SpannableStringBuilder replace(int st, int en, CharSequence source) {
        CharSequence added = source != null ? source : "";
        return replace(st, en, added, 0, added.length());
    }

    @Override
    public SpannableStringBuilder replace(int st, int en, CharSequence source, int start, int end) {
        int added = end - start;
        int removed = en - st;
        sb.replace(st, en, source.subSequence(start, end).toString());
        for (Span span : spans) {
            boolean growsAtEnd = span.flags == SPAN_EXCLUSIVE_INCLUSIVE || span.flags == SPAN_INCLUSIVE_INCLUSIVE;
            boolean growsAtStart = span.flags == SPAN_INCLUSIVE_EXCLUSIVE || span.flags == SPAN_INCLUSIVE_INCLUSIVE;
            span.start = moved(span.start, st, en, added - removed, !growsAtStart);
            span.end = moved(span.end, st, en, added - removed, growsAtEnd);
        }
        spans.removeIf(span -> removed > 0 && span.end <= span.start);
        copySpans(source, start, end, st);
        return this;
    }

    /** Desktop: other letters under the same spans; {@code letters} is as long as the text. */
    public SpannableStringBuilder replaceKeepingSpans(String letters) {
        sb.replace(0, sb.length(), letters);
        return this;
    }

    private static int moved(int at, int from, int to, int by, boolean pushed) {
        if (at < from || at == from && !pushed) {
            return at;
        }
        return at >= to ? at + by : Math.min(at, to + by);
    }

    @Override
    public SpannableStringBuilder insert(int where, CharSequence text, int start, int end) {
        return replace(where, where, text, start, end);
    }

    @Override public SpannableStringBuilder insert(int where, CharSequence text) { return replace(where, where, text); }
    @Override public SpannableStringBuilder delete(int st, int en) { return replace(st, en, ""); }

    @Override
    public void clear() {
        sb.setLength(0);
        spans.clear();
    }

    @Override public void clearSpans() { spans.clear(); }

    @Override
    public void setSpan(Object what, int start, int end, int flags) {
        if (what == null) {
            return;
        }
        if (start < 0 || end < start || end > length()) {
            throw new IndexOutOfBoundsException("setSpan (" + start + " ... " + end + ") ends beyond length " + length());
        }
        removeSpan(what);
        spans.add(new Span(what, start, end, flags));
    }

    @Override public void removeSpan(Object what) { spans.removeIf(span -> span.what == what); }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T[] getSpans(int start, int end, Class<T> type) {
        Class<T> wanted = type != null ? type : (Class<T>) Object.class;
        List<T> found = new ArrayList<>();
        for (Span span : spans) {
            boolean touches = span.start <= end && span.end >= start
                && (span.start == span.end || start == end || span.start < end && span.end > start);
            if (touches && wanted.isInstance(span.what)) {
                found.add(wanted.cast(span.what));
            }
        }
        return found.toArray((T[]) Array.newInstance(wanted, 0));
    }

    private Span find(Object tag) {
        for (Span span : spans) {
            if (span.what == tag) {
                return span;
            }
        }
        return null;
    }

    @Override
    public int getSpanStart(Object tag) {
        Span span = find(tag);
        return span != null ? span.start : -1;
    }

    @Override
    public int getSpanEnd(Object tag) {
        Span span = find(tag);
        return span != null ? span.end : -1;
    }

    @Override
    public int getSpanFlags(Object tag) {
        Span span = find(tag);
        return span != null ? span.flags : 0;
    }

    @Override
    public int nextSpanTransition(int start, int limit, Class type) {
        int next = limit;
        for (Span span : spans) {
            if (type == null || type.isInstance(span.what)) {
                if (span.start > start && span.start < next) {
                    next = span.start;
                }
                if (span.end > start && span.end < next) {
                    next = span.end;
                }
            }
        }
        return next;
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof SpannableStringBuilder && other.toString().equals(toString())
            && ((SpannableStringBuilder) other).spans.size() == spans.size();
    }

    @Override public int hashCode() { return toString().hashCode(); }
}
