package android.view.animation;

import java.util.ArrayList;
import java.util.List;

/** Animations that run together. */
@android.annotation.Implemented
public class AnimationSet extends Animation {
    private final boolean shareInterpolator;
    private final List<Animation> parts = new ArrayList<>();
    private boolean ownDuration = false;

    public AnimationSet(boolean shareInterpolator) {
        this.shareInterpolator = shareInterpolator;
    }

    public void addAnimation(Animation a) { parts.add(a); }
    public List<Animation> getAnimations() { return parts; }

    @Override
    public void setDuration(long durationMillis) {
        super.setDuration(durationMillis);
        ownDuration = true;
    }

    @Override
    public void initialize(int width, int height, int parentWidth, int parentHeight) {
        for (Animation part : parts) {
            part.initialize(width, height, parentWidth, parentHeight);
        }
    }

    @Override
    long wholeTime() {
        long longest = 0L;
        for (Animation part : parts) {
            prepare(part);
            longest = Math.max(longest, part.wholeTime());
        }
        return getStartOffset() + longest;
    }

    /** Hands the set's own time and curve down, as Android does. */
    private void prepare(Animation part) {
        if (ownDuration) {
            part.setDuration(getDuration());
        }
        if (shareInterpolator) {
            part.setInterpolator(getInterpolator());
        }
    }

    @Override
    void at(long sinceStart, Transformation t) {
        for (int i = parts.size() - 1; i >= 0; i--) {
            Transformation own = new Transformation();
            parts.get(i).at(sinceStart - getStartOffset(), own);
            t.compose(own);
        }
    }
}
