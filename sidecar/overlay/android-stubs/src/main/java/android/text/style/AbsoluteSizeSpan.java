package android.text.style;

import android.text.TextPaint;

@android.annotation.Implemented
public class AbsoluteSizeSpan extends MetricAffectingSpan {
    private final int size;
    private final boolean dip;

    public AbsoluteSizeSpan(int size) {
        this(size, false);
    }

    public AbsoluteSizeSpan(int size, boolean dip) {
        this.size = size;
        this.dip = dip;
    }

    public int getSize() { return size; }
    @Override public void updateDrawState(TextPaint tp) { tp.setTextSize(dip ? size * tp.density : size); }
}
