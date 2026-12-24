package android.text.style;

import android.graphics.Typeface;
import android.text.TextPaint;

@android.annotation.Implemented
public class StyleSpan extends MetricAffectingSpan {
    private final int style;

    public StyleSpan(int style) {
        this.style = style;
    }

    public int getStyle() { return style; }

    @Override
    public void updateDrawState(TextPaint tp) {
        tp.setTypeface(Typeface.create(tp.getTypeface(), tp.getTypeface().getStyle() | style));
    }
}
