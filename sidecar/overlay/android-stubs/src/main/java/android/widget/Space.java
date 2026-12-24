package android.widget;

import android.content.Context;
import android.graphics.Canvas;
import android.util.AttributeSet;
import android.view.View;

/** Empty room between views. */
@android.annotation.Implemented
public class Space extends View {
    public Space() {
        this(null);
    }

    public Space(Context context) {
        super(context);
    }

    public Space(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    @Override public void draw(Canvas canvas) {}

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        setMeasuredDimension(resolveSize(getSuggestedMinimumWidth(), widthMeasureSpec),
            resolveSize(getSuggestedMinimumHeight(), heightMeasureSpec));
    }
}
