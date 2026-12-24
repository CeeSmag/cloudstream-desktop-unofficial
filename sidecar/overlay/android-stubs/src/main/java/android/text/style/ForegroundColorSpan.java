package android.text.style;

import android.text.TextPaint;

@android.annotation.Implemented
public class ForegroundColorSpan extends CharacterStyle {
    private final int color;

    public ForegroundColorSpan(int color) {
        this.color = color;
    }

    public int getForegroundColor() { return color; }
    @Override public void updateDrawState(TextPaint tp) { tp.setColor(color); }
}
