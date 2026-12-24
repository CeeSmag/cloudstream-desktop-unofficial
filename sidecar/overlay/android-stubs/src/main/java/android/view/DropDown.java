package android.view;

import android.app.Dialog;
import android.content.res.DesktopTheme;
import android.graphics.drawable.Drawable;
import android.widget.ListAdapter;
import android.widget.ListView;
import java.util.function.IntConsumer;

/**
 * The list a {@code Spinner} or a menu opens: a small window at the view it belongs to, closed by a
 * click beside it. Desktop only.
 */
public final class DropDown {
    private DropDown() {}

    public static Dialog show(View anchor, ListAdapter rows, int selected, Drawable background, IntConsumer chosen) {
        float density = anchor.getResources().getDisplayMetrics().density;
        ListView list = new ListView(anchor.getContext());
        list.setAdapter(rows);
        list.setPadding(0, Math.round(8 * density), 0, Math.round(8 * density));
        list.setClipToPadding(false);
        Dialog menu = new Dialog(anchor.getContext());
        menu.requestWindowFeature(Window.FEATURE_NO_TITLE);
        menu.setContentView(list);
        list.setOnItemClickListener((parent, view, position, id) -> {
            menu.dismiss();
            chosen.accept(position);
        });
        place(menu.getWindow(), anchor, list, rows, density);
        menu.getWindow().setBackgroundDrawable(background != null ? background : DesktopTheme.menuBackground(density));
        menu.setCanceledOnTouchOutside(true);
        menu.show();
        if (selected > 0) {
            list.setSelection(selected);
        }
        return menu;
    }

    /** Over the view it belongs to, as wide as it or as its widest row, and never off the screen. */
    private static void place(Window window, View anchor, ListView list, ListAdapter rows, float density) {
        int[] at = new int[2];
        anchor.getLocationOnScreen(at);
        int open = View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED);
        int width = anchor.getWidth();
        View reuse = null;
        for (int i = 0; i < Math.min(rows.getCount(), 15); i++) {
            reuse = rows.getView(i, reuse, list);
            reuse.measure(open, open);
            width = Math.max(width, reuse.getMeasuredWidth());
        }
        WindowManager.LayoutParams lp = window.getAttributes();
        lp.gravity = Gravity.TOP | Gravity.LEFT;
        lp.x = at[0];
        lp.y = at[1];
        lp.width = Math.max(width, Math.round(112 * density));
        lp.flags &= ~WindowManager.LayoutParams.FLAG_DIM_BEHIND;
        window.setAttributes(lp);
    }
}
