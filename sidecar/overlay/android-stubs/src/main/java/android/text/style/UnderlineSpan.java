package android.text.style;

import android.text.TextPaint;

@android.annotation.Implemented
public class UnderlineSpan extends CharacterStyle {
    @Override public void updateDrawState(TextPaint tp) { tp.setUnderlineText(true); }
}
