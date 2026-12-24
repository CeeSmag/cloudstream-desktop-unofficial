package com.google.android.material.bottomsheet;

import android.app.Dialog;
import android.content.Context;
import android.content.res.DesktopTheme;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.widget.FrameLayout;
import androidx.appcompat.app.AppCompatDialog;
import com.google.android.material.R;

/**
 * Overlay of the pinned stub: a sheet at the bottom of a window that fills the screen, as Material
 * Components builds it (Apache License 2.0) and with the values of the official app's style.
 */
@android.annotation.Implemented
public class BottomSheetDialog extends AppCompatDialog {
    /** {@code behavior_peekHeight} of the app's {@code AppBottomSheetStyle}. */
    private static final float APP_PEEK_DP = 512f;

    private final BottomSheetBehavior<FrameLayout> behavior = new BottomSheetBehavior<>();
    private final FrameLayout container;
    private final FrameLayout sheet;
    private boolean dismissWithAnimation = false;
    private boolean closeOnTouchOutside = true;

    public BottomSheetDialog(Context context) {
        this(context, 0);
    }

    public BottomSheetDialog(Context context, int theme) {
        super(context);
        float dp = density();
        getWindow().setFloating(false);
        getWindow().setBackgroundDrawable(null);
        getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        getWindow().setDimAmount(0.6f);
        requestWindowFeature(Window.FEATURE_NO_TITLE);

        container = new FrameLayout(getContext());
        container.setId(R.id.container);
        SheetParent coordinator = new SheetParent(getContext(), behavior);
        coordinator.setId(R.id.coordinator);
        View outside = new View(getContext());
        outside.setId(R.id.touch_outside);
        outside.setSoundEffectsEnabled(false);
        outside.setFocusable(false);
        outside.setOnClickListener(view -> onOutside());
        sheet = new FrameLayout(getContext());
        sheet.setId(R.id.design_bottom_sheet);
        sheet.setBackground(DesktopTheme.sheetBackground(dp));
        // A click on the sheet itself is not one beside it.
        sheet.setOnTouchListener((view, event) -> true);
        coordinator.addView(outside, new FrameLayout.LayoutParams(-1, -1));
        coordinator.addView(sheet, new FrameLayout.LayoutParams(-1, -2, Gravity.CENTER_HORIZONTAL | Gravity.TOP));
        container.addView(coordinator, new FrameLayout.LayoutParams(-1, -1));

        behavior.setPeekHeight(Math.round(APP_PEEK_DP * dp));
        behavior.setMaxWidth(Math.round(640f * dp));
        behavior.setHideable(true);
        BottomSheetBehavior.attach(sheet, behavior);
        behavior.addBottomSheetCallback(new BottomSheetBehavior.BottomSheetCallback() {
            @Override
            public void onStateChanged(View bottomSheet, int newState) {
                if (newState == BottomSheetBehavior.STATE_HIDDEN) {
                    cancel();
                }
            }

            @Override
            public void onSlide(View bottomSheet, float slideOffset) {}
        });
    }

    private void onOutside() {
        if (isCancelable() && isShowing() && closeOnTouchOutside) {
            cancel();
        }
    }

    public BottomSheetBehavior<FrameLayout> getBehavior() { return behavior; }
    public void setDismissWithAnimation(boolean dismissWithAnimation) { this.dismissWithAnimation = dismissWithAnimation; }
    public boolean getDismissWithAnimation() { return dismissWithAnimation; }

    @Override
    public void setCancelable(boolean cancelable) {
        super.setCancelable(cancelable);
        behavior.setHideable(cancelable);
    }

    @Override
    public void setCanceledOnTouchOutside(boolean cancel) {
        super.setCanceledOnTouchOutside(cancel);
        closeOnTouchOutside = cancel;
    }

    @Override public void setContentView(View view) { wrap(view, null); }
    @Override public void setContentView(View view, ViewGroup.LayoutParams params) { wrap(view, params); }

    @Override
    public void setContentView(int layoutResID) {
        wrap(LayoutInflater.from(getContext()).inflate(layoutResID, sheet, false), null);
    }

    private void wrap(View view, ViewGroup.LayoutParams params) {
        sheet.removeAllViews();
        if (view != null) {
            if (params != null) {
                sheet.addView(view, params);
            } else {
                sheet.addView(view);
            }
        }
        if (container.getParent() == null) {
            super.setContentView(container, new ViewGroup.LayoutParams(-1, -1));
        }
    }

    /** The sheet can be asked for before it has any content, as plugins do in {@code onCreateDialog}. */
    @Override
    public <T extends View> T findViewById(int id) {
        T found = super.findViewById(id);
        return found != null ? found : container.findViewById(id);
    }

    @Override
    protected void onStart() {
        super.onStart();
        if (container.getParent() == null) {
            wrap(null, null);
        }
        if (behavior.getState() == BottomSheetBehavior.STATE_HIDDEN) {
            behavior.setState(BottomSheetBehavior.STATE_COLLAPSED);
        }
    }

    @Override
    public void cancel() {
        if (!dismissWithAnimation || behavior.getState() == BottomSheetBehavior.STATE_HIDDEN) {
            super.cancel();
        } else {
            behavior.setState(BottomSheetBehavior.STATE_HIDDEN);
        }
    }

    /** Android draws no title above a sheet. */
    @Override public void setTitle(CharSequence title) {}
}
