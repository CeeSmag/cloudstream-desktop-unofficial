package com.google.android.material.textfield;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.content.res.DesktopTheme;
import android.util.AttributeSet;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/** A text field with its hint as a label above it and a line for help or a mistake below it. */
@android.annotation.Implemented
public class TextInputLayout extends LinearLayout {
    private final TextView label;
    private final TextView below;
    private EditText field;
    private CharSequence helper;
    private CharSequence error;

    public TextInputLayout(Context context) {
        this(context, null);
    }

    public TextInputLayout(Context context, AttributeSet attrs) {
        super(context, attrs);
        setOrientation(VERTICAL);
        label = line(DesktopTheme.GRAY_TEXT);
        below = line(DesktopTheme.GRAY_TEXT);
        super.addView(label, -1, new LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT));
        super.addView(below, -1, new LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT));
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            setHint(values.text("hint"));
            setHelperText(values.text("helperText"));
        }
    }

    public TextInputLayout(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    private TextView line(int color) {
        TextView view = new TextView(getContext());
        view.setTextSize(12f);
        view.setTextColor(color);
        int side = Math.round(4 * getResources().getDisplayMetrics().density);
        view.setPadding(side, 0, side, 0);
        view.setVisibility(GONE);
        return view;
    }

    @Override
    public void addView(View child, int index, ViewGroup.LayoutParams params) {
        if (child instanceof EditText) {
            field = (EditText) child;
            if (label.getText().length() == 0 && field.getHint().length() > 0) {
                setHint(field.getHint());
            }
            super.addView(child, 1, params);
            return;
        }
        super.addView(child, index, params);
    }

    public EditText getEditText() { return field; }

    public void setHint(CharSequence hint) {
        label.setText(hint);
        label.setVisibility(hint == null || hint.length() == 0 ? GONE : VISIBLE);
    }

    public CharSequence getHint() { return label.getText(); }

    public void setHelperText(CharSequence text) {
        helper = text;
        showBelow();
    }

    public void setError(CharSequence text) {
        error = text;
        showBelow();
    }

    public CharSequence getError() { return error; }
    public void setErrorEnabled(boolean enabled) {}
    public void setHintEnabled(boolean enabled) { label.setVisibility(enabled ? VISIBLE : GONE); }
    public void setEndIconMode(int endIconMode) {}
    public void setBoxBackgroundMode(int mode) {}
    public void setBoxBackgroundColor(int color) {}
    public void setBoxStrokeColor(int color) {}
    public void setDefaultHintTextColor(ColorStateList color) { label.setTextColor(color); }
    public void setHintTextColor(ColorStateList color) {}

    private void showBelow() {
        CharSequence text = error != null ? error : helper;
        below.setText(text);
        below.setTextColor(error != null ? 0xFFF2B8B5 : DesktopTheme.GRAY_TEXT);
        below.setVisibility(text == null || text.length() == 0 ? GONE : VISIBLE);
    }
}
