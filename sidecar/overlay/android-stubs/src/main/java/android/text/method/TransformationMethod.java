package android.text.method;

import android.view.View;

/** Shows a text differently from what it is: a password as dots. */
@android.annotation.Implemented
public interface TransformationMethod {
    CharSequence getTransformation(CharSequence source, View view);
}
