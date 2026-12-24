package android.text.method;

import android.view.View;

@android.annotation.Implemented
public class PasswordTransformationMethod implements TransformationMethod {
    private static final PasswordTransformationMethod INSTANCE = new PasswordTransformationMethod();

    public static PasswordTransformationMethod getInstance() { return INSTANCE; }

    @Override
    public CharSequence getTransformation(CharSequence source, View view) { return "\u2022".repeat(source.length()); }
}
