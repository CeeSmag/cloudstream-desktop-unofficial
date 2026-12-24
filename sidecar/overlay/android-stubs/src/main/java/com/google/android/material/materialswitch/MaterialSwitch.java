package com.google.android.material.materialswitch;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopTheme;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.util.AttributeSet;
import androidx.appcompat.widget.SwitchCompat;

/** Material 3's switch: a wide track with an outline, and a thumb that grows when it is on. */
@android.annotation.Implemented
public class MaterialSwitch extends SwitchCompat {
    public MaterialSwitch(Context context) {
        super(context);
    }

    public MaterialSwitch(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public MaterialSwitch(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs);
    }

    @Override protected float widthDp() { return 52f; }
    @Override protected float heightDp() { return 32f; }

    private int pick(ColorStateList tint, int on, int off) {
        return tint != null ? tint.getColorForState(getDrawableState(), tint.getDefaultColor()) : isChecked() ? on : off;
    }

    @Override
    protected void drawSwitch(Canvas canvas, RectF box, float position, float dp) {
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        float round = box.height() / 2f;
        paint.setColor(pick(getTrackTintList(), DesktopTheme.PRIMARY, 0xFF36343B));
        canvas.drawRoundRect(box, round, round, paint);
        if (!isChecked()) {
            RectF line = new RectF(box.left + dp, box.top + dp, box.right - dp, box.bottom - dp);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(2f * dp);
            paint.setColor(0xFF938F99);
            canvas.drawRoundRect(line, round - dp, round - dp, paint);
            paint.setStyle(Paint.Style.FILL);
        }
        float radius = (isPressed() ? 14f : 8f + 4f * position) * dp;
        paint.setColor(pick(getThumbTintList(), DesktopTheme.ON_PRIMARY, 0xFF938F99));
        canvas.drawCircle(box.left + (16f + 20f * position) * dp, box.centerY(), radius, paint);
    }
}
