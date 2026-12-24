package androidx.core.view;

import android.view.View;

@android.annotation.Implemented
public interface OnApplyWindowInsetsListener {
    WindowInsetsCompat onApplyWindowInsets(View v, WindowInsetsCompat insets);
}
