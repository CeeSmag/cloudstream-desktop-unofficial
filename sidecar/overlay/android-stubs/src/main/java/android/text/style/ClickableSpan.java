package android.text.style;

import android.text.TextPaint;
import android.view.View;

/** Text that can be clicked; the text view calls {@link #onClick}. */
@android.annotation.Implemented
public abstract class ClickableSpan extends CharacterStyle {
    public abstract void onClick(View widget);

    @Override
    public void updateDrawState(TextPaint ds) {
        ds.setColor(ds.linkColor);
        ds.setUnderlineText(true);
    }
}
