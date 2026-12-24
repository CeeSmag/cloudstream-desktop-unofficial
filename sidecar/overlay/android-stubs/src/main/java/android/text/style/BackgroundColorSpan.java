package android.text.style;

import android.text.TextPaint;

@android.annotation.Implemented
public class BackgroundColorSpan extends CharacterStyle {
    private final int color;

    public BackgroundColorSpan(int color) {
        this.color = color;
    }

    public int getBackgroundColor() { return color; }
    @Override public void updateDrawState(TextPaint tp) { tp.bgColor = color; }
}
