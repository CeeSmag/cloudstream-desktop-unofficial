package com.google.android.material.textfield;

import android.content.Context;
import android.util.AttributeSet;

/** The field inside a {@link TextInputLayout}. */
@android.annotation.Implemented
public class TextInputEditText extends androidx.appcompat.widget.AppCompatEditText {
    public TextInputEditText(Context context) {
        super(context);
    }

    public TextInputEditText(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public TextInputEditText(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }
}
