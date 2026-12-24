package android.app;

import android.content.Context;
import android.content.DialogInterface;
import android.content.res.ColorStateList;
import android.content.res.DesktopTheme;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.WidgetDrawable;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckedTextView;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListAdapter;
import android.widget.ListView;
import android.widget.TextView;
import androidx.core.widget.NestedScrollView;

/**
 * What an alert dialog shows: AppCompat's {@code abc_alert_dialog_material} layout with the colours
 * and buttons the official app gives it, or Android's own look for Android's own class.
 */
final class AlertPanel {
    private static final int MATCH = ViewGroup.LayoutParams.MATCH_PARENT;
    private static final int WRAP = ViewGroup.LayoutParams.WRAP_CONTENT;

    private final AlertDialog dialog;
    private final Context context;
    private final boolean appLook;
    private final float dp;
    private CharSequence message;
    private TextView titleView;
    private TextView messageView;
    private View customView;
    private int[] customSpacing;
    private View customTitle;
    private Drawable icon;
    private ListView listView;
    private final CharSequence[] buttonTexts = new CharSequence[3];
    private final DialogInterface.OnClickListener[] buttonListeners = new DialogInterface.OnClickListener[3];
    private final Button[] buttons = new Button[3];

    AlertPanel(AlertDialog dialog, Context context, boolean appLook) {
        this.dialog = dialog;
        this.context = context;
        this.appLook = appLook;
        dp = context.getResources().getDisplayMetrics().density;
    }

    private int px(float value) { return Math.round(value * dp); }

    // ---- what it shall show ----

    void setTitle(CharSequence title) {
        if (titleView != null) {
            titleView.setText(title);
        }
    }

    void setMessage(CharSequence message) {
        this.message = message;
        if (messageView != null) {
            messageView.setText(message);
        }
    }

    void setView(View view, int[] spacing) {
        customView = view;
        customSpacing = spacing;
    }

    void setCustomTitle(View view) { customTitle = view; }
    void setIcon(Drawable icon) { this.icon = icon; }

    /** Buttons are -1, -2 and -3. */
    void setButton(int which, CharSequence text, DialogInterface.OnClickListener listener) {
        buttonTexts[-which - 1] = text;
        buttonListeners[-which - 1] = listener;
        if (buttons[-which - 1] != null) {
            buttons[-which - 1].setText(text);
        }
    }

    Button button(int which) { return which <= -1 && which >= -3 ? buttons[-which - 1] : null; }
    ListView list() { return listView; }

    void setItems(CharSequence[] items, DialogInterface.OnClickListener listener) {
        setAdapter(new Rows(items, null), listener);
    }

    void setAdapter(ListAdapter adapter, DialogInterface.OnClickListener listener) {
        list(adapter, ListView.CHOICE_MODE_NONE);
        listView.setOnItemClickListener((parent, view, position, id) -> {
            click(listener, position);
            dialog.dismiss();
        });
    }

    void setSingleChoice(CharSequence[] items, int checked, DialogInterface.OnClickListener listener) {
        setSingleChoice(new Rows(items, WidgetDrawable.Kind.RADIO), checked, listener);
    }

    void setSingleChoice(ListAdapter adapter, int checked, DialogInterface.OnClickListener listener) {
        list(adapter, ListView.CHOICE_MODE_SINGLE);
        if (checked >= 0) {
            listView.setItemChecked(checked, true);
            listView.setSelection(checked);
        }
        listView.setOnItemClickListener((parent, view, position, id) -> click(listener, position));
    }

    void setMultiChoice(CharSequence[] items, boolean[] checked, DialogInterface.OnMultiChoiceClickListener listener) {
        list(new Rows(items, WidgetDrawable.Kind.CHECK_BOX), ListView.CHOICE_MODE_MULTIPLE);
        for (int i = 0; checked != null && i < checked.length; i++) {
            listView.setItemChecked(i, checked[i]);
        }
        listView.setOnItemClickListener((parent, view, position, id) -> {
            boolean now = listView.isItemChecked(position);
            if (checked != null && position < checked.length) {
                checked[position] = now;
            }
            if (listener != null) {
                listener.onClick(dialog, position, now);
            }
        });
    }

    private void click(DialogInterface.OnClickListener listener, int which) {
        if (listener != null) {
            listener.onClick(dialog, which);
        }
    }

    private void list(ListAdapter adapter, int mode) {
        listView = new ListView(context);
        listView.setAdapter(adapter);
        listView.setChoiceMode(mode);
    }

    /** The rows of a list: AppCompat's {@code abc_select_dialog_*_material}. */
    private final class Rows extends ArrayAdapter<CharSequence> {
        private final WidgetDrawable.Kind mark;

        Rows(CharSequence[] items, WidgetDrawable.Kind mark) {
            super(context, 0, items);
            this.mark = mark;
        }

        @Override
        public View getView(int position, View reuse, ViewGroup parent) {
            CheckedTextView row = reuse instanceof CheckedTextView ? (CheckedTextView) reuse : newRow();
            row.setText(getItem(position));
            return row;
        }

        private CheckedTextView newRow() {
            CheckedTextView row = new CheckedTextView(context);
            row.setId(android.R.id.text1);
            row.setTextSize(16f);
            row.setTypeface(Typeface.DEFAULT);
            row.setMinHeight(px(48));
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setEllipsize(TextUtils.TruncateAt.MARQUEE);
            row.setPadding(px(mark == null ? 24 : 20), 0, px(24), 0);
            if (mark != null) {
                row.setCompoundDrawablesWithIntrinsicBounds(new WidgetDrawable(mark, dp), null, null, null);
                row.setCompoundDrawablePadding(px(20));
            }
            row.setLayoutParams(new ViewGroup.LayoutParams(MATCH, WRAP));
            return row;
        }
    }

    // ---- the views ----

    View build(CharSequence title) {
        AlertLayout panel = new AlertLayout(context);
        boolean hasTitle = customTitle != null || title != null && title.length() > 0 || icon != null;
        boolean hasButtons = buttonTexts[0] != null || buttonTexts[1] != null || buttonTexts[2] != null;
        if (hasTitle) {
            panel.addView(customTitle != null ? customTitle : titleRow(title), new LinearLayout.LayoutParams(MATCH, WRAP));
        }
        boolean hasMessage = message != null && message.length() > 0;
        if (hasMessage || listView != null) {
            View content = hasMessage ? messagePanel(hasTitle, hasButtons) : listPanel(hasTitle, hasButtons);
            panel.addMiddle(content);
        }
        if (customView != null) {
            panel.addMiddle(customPanel());
        }
        if (hasButtons) {
            panel.addView(buttonBar(), new LinearLayout.LayoutParams(MATCH, WRAP));
        }
        return panel;
    }

    private TextView text(float size, int color) {
        TextView view = new TextView(context);
        view.setTypeface(Typeface.DEFAULT);
        view.setTextSize(size);
        view.setTextColor(color);
        return view;
    }

    private View titleRow(CharSequence title) {
        LinearLayout row = new LinearLayout(context);
        row.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        row.setPadding(px(24), px(18), px(24), 0);
        if (icon != null) {
            ImageView image = new ImageView(context);
            image.setImageDrawable(icon);
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(px(32), px(32));
            lp.setMarginEnd(px(8));
            row.addView(image, lp);
        }
        titleView = text(20f, appLook ? DesktopTheme.GRAY_TEXT : DesktopTheme.TEXT);
        titleView.setId(android.R.id.title);
        titleView.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        titleView.setSingleLine(true);
        titleView.setEllipsize(TextUtils.TruncateAt.END);
        titleView.setText(title);
        row.addView(titleView, new LinearLayout.LayoutParams(MATCH, WRAP));
        return row;
    }

    private View messagePanel(boolean hasTitle, boolean hasButtons) {
        LinearLayout column = new LinearLayout(context);
        column.setOrientation(LinearLayout.VERTICAL);
        column.setPadding(px(24), hasTitle ? 0 : px(18), px(24), hasButtons ? 0 : px(18));
        messageView = text(16f, appLook ? DesktopTheme.GRAY_TEXT : DesktopTheme.TEXT);
        messageView.setId(android.R.id.message);
        messageView.setText(message);
        column.addView(messageView, new LinearLayout.LayoutParams(MATCH, WRAP));
        if (listView != null) {
            column.addView(listView, new LinearLayout.LayoutParams(MATCH, WRAP));
        }
        NestedScrollView scroll = new NestedScrollView(context);
        scroll.setClipToPadding(false);
        scroll.setMinimumHeight(px(48));
        scroll.addView(column, new FrameLayout.LayoutParams(MATCH, WRAP));
        return scroll;
    }

    private View listPanel(boolean hasTitle, boolean hasButtons) {
        listView.setPadding(0, px(8), 0, hasButtons ? 0 : px(8));
        listView.setClipToPadding(false);
        listView.setMinimumHeight(px(hasTitle ? 48 : 0));
        return listView;
    }

    private View customPanel() {
        FrameLayout frame = new FrameLayout(context);
        frame.setMinimumHeight(px(48));
        if (customSpacing != null) {
            frame.setPadding(customSpacing[0], customSpacing[1], customSpacing[2], customSpacing[3]);
        }
        frame.addView(customView, new FrameLayout.LayoutParams(MATCH, MATCH));
        return frame;
    }

    private View buttonBar() {
        ButtonBar bar = new ButtonBar(context);
        bar.setPadding(px(12), px(4), px(12), px(4));
        bar.setGravity(Gravity.BOTTOM);
        Button neutral = newButton(DialogInterface.BUTTON_NEUTRAL);
        Button negative = newButton(DialogInterface.BUTTON_NEGATIVE);
        Button positive = newButton(DialogInterface.BUTTON_POSITIVE);
        bar.fill(neutral, negative, positive);
        return bar;
    }

    private Button newButton(int which) {
        int index = -which - 1;
        Button button = appLook ? appButton(which) : plainButton();
        button.setText(buttonTexts[index]);
        button.setVisibility(buttonTexts[index] == null || buttonTexts[index].length() == 0 ? View.GONE : View.VISIBLE);
        button.setOnClickListener(view -> {
            click(buttonListeners[index], which);
            dialog.dismiss();
        });
        buttons[index] = button;
        return button;
    }

    /** The app's {@code WhiteButton.Dialog} for the main button and {@code BlackButton.Dialog} for the others. */
    private Button appButton(int which) {
        boolean white = which == DialogInterface.BUTTON_POSITIVE;
        int face = white ? DesktopTheme.TEXT : DesktopTheme.ICON_GRAY;
        int ink = white ? DesktopTheme.ICON_GRAY : DesktopTheme.TEXT;
        com.google.android.material.button.MaterialButton button = new com.google.android.material.button.MaterialButton(context);
        button.setBackgroundTintList(ColorStateList.valueOf(face));
        button.setTextColor(ink);
        button.setTextSize(15f);
        button.setTypeface(Typeface.DEFAULT_BOLD);
        button.setCornerRadius(px(4));
        button.setInsetTop(px(5));
        button.setInsetBottom(px(5));
        button.setPadding(px(5), px(5), px(5), px(5));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(WRAP, WRAP);
        lp.setMargins(px(5), 0, px(5), 0);
        button.setLayoutParams(lp);
        return button;
    }

    /** Material's borderless button of a platform dialog. */
    private Button plainButton() {
        Button button = new Button(context);
        button.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        button.setTextSize(14f);
        button.setAllCaps(true);
        button.setTextColor(DesktopTheme.ACCENT);
        button.setMinWidth(px(64));
        button.setBackground(DesktopTheme.INSTANCE.drawable(android.R.attr.selectableItemBackground));
        button.setPadding(px(8), 0, px(8), 0);
        button.setLayoutParams(new LinearLayout.LayoutParams(WRAP, WRAP));
        return button;
    }
}
