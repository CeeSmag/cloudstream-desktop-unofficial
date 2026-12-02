package android.graphics.drawable;

import java.util.ArrayList;
import java.util.List;

@android.annotation.Stub
public class StateListDrawable extends Drawable {
    private final List<Drawable> states = new ArrayList<>();

    public StateListDrawable() {}

    public void addState(int[] stateSet, Drawable drawable) {
        if (drawable != null) {
            states.add(drawable);
        }
    }

    public int getStateCount() {
        return states.size();
    }

    public Drawable getStateDrawable(int index) {
        if (index < 0 || index >= states.size()) {
            return null;
        }
        return states.get(index);
    }

    public void setEnterFadeDuration(int ms) {}

    public void setExitFadeDuration(int ms) {}
}
