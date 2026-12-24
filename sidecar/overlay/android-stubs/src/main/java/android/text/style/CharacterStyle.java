package android.text.style;

import android.text.TextPaint;

/** Overlay of the pinned stub: a mark that changes how the text below it is drawn. */
@android.annotation.Implemented
public abstract class CharacterStyle {
    public void updateDrawState(TextPaint tp) {}
}
