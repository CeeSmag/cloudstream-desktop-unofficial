package android.app;

import android.content.Context;
import android.content.DialogInterface;
import android.content.res.DesktopTheme;
import android.graphics.drawable.Drawable;
import android.os.Bundle;
import android.view.View;
import android.widget.AdapterView;
import android.widget.Button;
import android.widget.ListAdapter;
import android.widget.ListView;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

/** Overlay of the pinned stub: a dialog with a title, a text or list or view, and up to three buttons. */
@android.annotation.Implemented
public class AlertDialog extends Dialog implements DialogInterface {
    public static final int THEME_DEVICE_DEFAULT_DARK = 4;

    private final AlertPanel panel;

    public AlertDialog(Context context) {
        this(context, 0);
    }

    protected AlertDialog(Context context, int themeResId) {
        super(context, 0);
        panel = new AlertPanel(this, getContext(), appLook());
        getWindow().requestFeature(android.view.Window.FEATURE_NO_TITLE);
        getWindow().setBackgroundDrawable(appLook() ? DesktopTheme.alertBackground(density())
            : DesktopTheme.dialogBackground(density()));
    }

    /** AppCompat's dialogs are the ones the app restyles; Android's own keep Android's look. */
    protected boolean appLook() { return false; }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(panel.build(title()));
    }

    /** {@code null} until the dialog is shown or created, as on Android. */
    public Button getButton(int whichButton) { return panel.button(whichButton); }
    public ListView getListView() { return panel.list(); }
    public void setMessage(CharSequence message) { panel.setMessage(message); }

    @Override
    public void setTitle(CharSequence title) {
        super.setTitle(title);
        panel.setTitle(title);
    }

    public void setView(View view) { panel.setView(view, null); }

    public void setView(View view, int left, int top, int right, int bottom) {
        panel.setView(view, new int[] {left, top, right, bottom});
    }

    public void setCustomTitle(View customTitleView) { panel.setCustomTitle(customTitleView); }
    public void setIcon(Drawable icon) { panel.setIcon(icon); }
    public void setIcon(int resId) { setIcon(resId == 0 ? null : getContext().getDrawable(resId)); }

    public void setButton(int whichButton, CharSequence text, DialogInterface.OnClickListener listener) {
        panel.setButton(whichButton, text, listener);
    }

    /** Collects what the dialog shall have; {@link #create} makes it. */
    public static class Builder {
        private final Context context;
        private final List<Consumer<AlertDialog>> steps = new ArrayList<>();
        private boolean cancelable = true;

        public Builder(Context context) {
            this(context, 0);
        }

        public Builder(Context context, int themeResId) {
            this.context = context != null ? context : android.content.DesktopContextProvider.INSTANCE.getContext();
        }

        protected AlertDialog createDialog(Context context) { return new AlertDialog(context); }
        public Context getContext() { return context; }

        private Builder step(Consumer<AlertDialog> step) {
            steps.add(step);
            return this;
        }

        private CharSequence textOf(int id) { return context.getResources().getText(id); }
        public Builder setTitle(CharSequence title) { return step(dialog -> dialog.setTitle(title)); }
        public Builder setTitle(int titleId) { return setTitle(textOf(titleId)); }
        public Builder setMessage(CharSequence message) { return step(dialog -> dialog.setMessage(message)); }
        public Builder setMessage(int messageId) { return setMessage(textOf(messageId)); }
        public Builder setView(View view) { return step(dialog -> dialog.setView(view)); }

        public Builder setView(int layoutResId) {
            return step(dialog -> dialog.setView(android.view.LayoutInflater.from(context).inflate(layoutResId, null)));
        }

        public Builder setCustomTitle(View customTitleView) { return step(dialog -> dialog.setCustomTitle(customTitleView)); }
        public Builder setIcon(int iconId) { return step(dialog -> dialog.setIcon(iconId)); }
        public Builder setIcon(Drawable icon) { return step(dialog -> dialog.setIcon(icon)); }

        private Builder button(int which, CharSequence text, DialogInterface.OnClickListener listener) {
            return step(dialog -> dialog.setButton(which, text, listener));
        }

        public Builder setPositiveButton(CharSequence text, DialogInterface.OnClickListener listener) {
            return button(BUTTON_POSITIVE, text, listener);
        }

        public Builder setPositiveButton(int textId, DialogInterface.OnClickListener listener) {
            return setPositiveButton(textOf(textId), listener);
        }

        public Builder setNegativeButton(CharSequence text, DialogInterface.OnClickListener listener) {
            return button(BUTTON_NEGATIVE, text, listener);
        }

        public Builder setNegativeButton(int textId, DialogInterface.OnClickListener listener) {
            return setNegativeButton(textOf(textId), listener);
        }

        public Builder setNeutralButton(CharSequence text, DialogInterface.OnClickListener listener) {
            return button(BUTTON_NEUTRAL, text, listener);
        }

        public Builder setNeutralButton(int textId, DialogInterface.OnClickListener listener) {
            return setNeutralButton(textOf(textId), listener);
        }

        public Builder setItems(CharSequence[] items, DialogInterface.OnClickListener listener) {
            return step(dialog -> dialog.panel.setItems(items, listener));
        }

        public Builder setItems(int itemsId, DialogInterface.OnClickListener listener) {
            return setItems(context.getResources().getTextArray(itemsId), listener);
        }

        public Builder setAdapter(ListAdapter adapter, DialogInterface.OnClickListener listener) {
            return step(dialog -> dialog.panel.setAdapter(adapter, listener));
        }

        public Builder setSingleChoiceItems(CharSequence[] items, int checkedItem, DialogInterface.OnClickListener listener) {
            return step(dialog -> dialog.panel.setSingleChoice(items, checkedItem, listener));
        }

        public Builder setSingleChoiceItems(int itemsId, int checkedItem, DialogInterface.OnClickListener listener) {
            return setSingleChoiceItems(context.getResources().getTextArray(itemsId), checkedItem, listener);
        }

        public Builder setSingleChoiceItems(ListAdapter adapter, int checkedItem, DialogInterface.OnClickListener listener) {
            return step(dialog -> dialog.panel.setSingleChoice(adapter, checkedItem, listener));
        }

        public Builder setMultiChoiceItems(CharSequence[] items, boolean[] checkedItems,
                DialogInterface.OnMultiChoiceClickListener listener) {
            return step(dialog -> dialog.panel.setMultiChoice(items, checkedItems, listener));
        }

        public Builder setMultiChoiceItems(int itemsId, boolean[] checkedItems,
                DialogInterface.OnMultiChoiceClickListener listener) {
            return setMultiChoiceItems(context.getResources().getTextArray(itemsId), checkedItems, listener);
        }

        public Builder setOnItemSelectedListener(AdapterView.OnItemSelectedListener listener) { return this; }

        public Builder setCancelable(boolean cancelable) {
            this.cancelable = cancelable;
            return this;
        }

        public Builder setOnDismissListener(DialogInterface.OnDismissListener listener) {
            return step(dialog -> dialog.setOnDismissListener(listener));
        }

        public Builder setOnCancelListener(DialogInterface.OnCancelListener listener) {
            return step(dialog -> dialog.setOnCancelListener(listener));
        }

        public Builder setOnKeyListener(DialogInterface.OnKeyListener listener) {
            return step(dialog -> dialog.setOnKeyListener(listener));
        }

        /** Kept from the pinned stub (not an Android signature). */
        public Builder setOnShowListener(DialogInterface.OnShowListener listener) {
            return step(dialog -> dialog.setOnShowListener(listener));
        }

        public AlertDialog create() {
            AlertDialog dialog = createDialog(context);
            steps.forEach(step -> step.accept(dialog));
            dialog.setCancelable(cancelable);
            if (cancelable) {
                dialog.setCanceledOnTouchOutside(true);
            }
            return dialog;
        }

        public AlertDialog show() {
            AlertDialog dialog = create();
            dialog.show();
            return dialog;
        }
    }
}
