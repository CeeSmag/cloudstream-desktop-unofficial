package android.text.style;

import android.text.TextPaint;

@android.annotation.Implemented
public abstract class MetricAffectingSpan extends CharacterStyle {
    public void updateMeasureState(TextPaint textPaint) { updateDrawState(textPaint); }
}
