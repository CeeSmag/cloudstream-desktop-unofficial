package android.widget;

import android.content.Context;
import android.content.res.DesktopAttributes;
import android.util.AttributeSet;
import android.view.View;
import android.view.ViewGroup;

/** Overlay of the pinned stub: radio buttons of which one is on. */
@android.annotation.Implemented
public class RadioGroup extends LinearLayout {
    public interface OnCheckedChangeListener {
        void onCheckedChanged(RadioGroup group, int checkedId);
    }

    public static class LayoutParams extends LinearLayout.LayoutParams {
        public LayoutParams(int w, int h) {
            super(w, h);
        }

        public LayoutParams(int w, int h, float weight) {
            super(w, h, weight);
        }

        public LayoutParams(ViewGroup.LayoutParams p) {
            super(p);
        }

        public LayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
        }
    }

    private int checkedId = View.NO_ID;
    private boolean changing = false;
    private OnCheckedChangeListener listener;

    public RadioGroup() {
        this(null);
    }

    public RadioGroup(Context context) {
        this(context, null);
    }

    public RadioGroup(Context context, AttributeSet attrs) {
        super(context, attrs);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values == null || !values.has("orientation")) {
            setOrientation(VERTICAL);
        }
        int first = values != null ? values.resourceId("checkedButton") : 0;
        checkedId = first != 0 ? first : View.NO_ID;
    }

    @Override
    public void onViewAdded(View child) {
        if (!(child instanceof RadioButton)) {
            return;
        }
        RadioButton button = (RadioButton) child;
        if (button.getId() == View.NO_ID) {
            button.setId(View.generateViewId());
        }
        button.groupListener = (which, on) -> onButton(which, on);
        if (button.isChecked()) {
            onButton(button, true);
        } else if (button.getId() == checkedId) {
            button.setChecked(true);
        }
    }

    @Override
    public void onViewRemoved(View child) {
        if (child instanceof RadioButton) {
            ((RadioButton) child).groupListener = null;
        }
    }

    private void onButton(CompoundButton which, boolean on) {
        if (changing || !on) {
            return;
        }
        select(which.getId());
    }

    private void select(int id) {
        changing = true;
        for (View child : children) {
            if (child instanceof RadioButton) {
                ((RadioButton) child).setChecked(child.getId() == id);
            }
        }
        changing = false;
        boolean other = checkedId != id;
        checkedId = id;
        if (other && listener != null) {
            listener.onCheckedChanged(this, id);
        }
    }

    public void check(int id) { select(id); }
    public void clearCheck() { select(View.NO_ID); }
    public int getCheckedRadioButtonId() { return checkedId; }
    public void setOnCheckedChangeListener(OnCheckedChangeListener listener) { this.listener = listener; }
}
