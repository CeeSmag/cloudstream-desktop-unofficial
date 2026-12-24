package android.app;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import java.util.ArrayList;
import java.util.List;

/**
 * Title, middle and buttons below each other, where only the middle gets smaller when there is not
 * enough room: AppCompat's {@code AlertDialogLayout}.
 */
final class AlertLayout extends LinearLayout {
    private final List<View> middle = new ArrayList<>();

    AlertLayout(Context context) {
        super(context);
        setOrientation(VERTICAL);
    }

    void addMiddle(View view) {
        middle.add(view);
        addView(view, new LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        super.onMeasure(widthMeasureSpec, MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED));
        int mode = MeasureSpec.getMode(heightMeasureSpec);
        int room = MeasureSpec.getSize(heightMeasureSpec);
        if (mode == MeasureSpec.UNSPECIFIED || getMeasuredHeight() <= room) {
            setMeasuredDimension(getMeasuredWidth(), mode == MeasureSpec.EXACTLY ? room : getMeasuredHeight());
            return;
        }
        int over = getMeasuredHeight() - room;
        for (int i = middle.size() - 1; i >= 0 && over > 0; i--) {
            View view = middle.get(i);
            int smaller = Math.max(0, view.getMeasuredHeight() - over);
            over -= view.getMeasuredHeight() - smaller;
            view.measure(MeasureSpec.makeMeasureSpec(view.getMeasuredWidth(), MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(smaller, MeasureSpec.EXACTLY));
        }
        setMeasuredDimension(getMeasuredWidth(), room);
    }
}
