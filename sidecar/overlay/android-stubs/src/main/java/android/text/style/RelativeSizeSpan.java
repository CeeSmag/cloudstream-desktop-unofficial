package android.text.style;

import android.text.TextPaint;

@android.annotation.Implemented
public class RelativeSizeSpan extends MetricAffectingSpan {
    private final float proportion;

    public RelativeSizeSpan(float proportion) {
        this.proportion = proportion;
    }

    public float getSizeChange() { return proportion; }
    @Override public void updateDrawState(TextPaint tp) { tp.setTextSize(tp.getTextSize() * proportion); }
}
