package android.text;

@android.annotation.Implemented
public class SpannableString extends SpannableStringBuilder {
    public SpannableString(CharSequence source) {
        super(source);
    }

    public static SpannableString valueOf(CharSequence source) {
        return source instanceof SpannableString ? (SpannableString) source : new SpannableString(source);
    }
}
