package android.text.style;

import android.graphics.Typeface;
import android.text.TextPaint;

@android.annotation.Implemented
public class TypefaceSpan extends MetricAffectingSpan {
    private final Typeface typeface;

    public TypefaceSpan(String family) {
        this(Typeface.create(family, Typeface.NORMAL));
    }

    public TypefaceSpan(Typeface typeface) {
        this.typeface = typeface;
    }

    @Override public void updateDrawState(TextPaint tp) { tp.setTypeface(typeface); }
}
