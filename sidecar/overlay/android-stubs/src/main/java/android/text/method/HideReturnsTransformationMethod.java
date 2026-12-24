package android.text.method;

import android.view.View;

/** What plugins set to show a password again: the text as it is. */
@android.annotation.Implemented
public class HideReturnsTransformationMethod implements TransformationMethod {
    private static final HideReturnsTransformationMethod INSTANCE = new HideReturnsTransformationMethod();

    public static HideReturnsTransformationMethod getInstance() { return INSTANCE; }

    @Override
    public CharSequence getTransformation(CharSequence source, View view) { return source; }
}
