package android.animation;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.List;

/** Animators that run together or one after the other. */
@android.annotation.Implemented
public final class AnimatorSet extends Animator {
    /** Groups that run one after the other; what is in a group runs together. */
    private final List<List<Animator>> steps = new ArrayList<>();
    private long startDelay = 0L;
    private long duration = -1L;
    private TimeInterpolator interpolator;
    private boolean running = false;

    /** Says what runs with, before or after an animator. */
    public class Builder {
        private final Animator anchor;

        Builder(Animator anchor) {
            this.anchor = anchor;
        }

        private int place() {
            for (int i = 0; i < steps.size(); i++) {
                if (steps.get(i).contains(anchor)) {
                    return i;
                }
            }
            return 0;
        }

        public Builder with(Animator anim) {
            steps.get(place()).add(anim);
            return this;
        }

        public Builder before(Animator anim) {
            steps.add(place() + 1, new ArrayList<>(List.of(anim)));
            return this;
        }

        public Builder after(Animator anim) {
            steps.add(place(), new ArrayList<>(List.of(anim)));
            return this;
        }
    }

    public void playTogether(Animator... items) {
        steps.clear();
        steps.add(new ArrayList<>(Arrays.asList(items)));
    }

    public void playTogether(Collection<Animator> items) { playTogether(items.toArray(new Animator[0])); }

    public void playSequentially(Animator... items) {
        steps.clear();
        for (Animator item : items) {
            steps.add(new ArrayList<>(List.of(item)));
        }
    }

    public void playSequentially(List<Animator> items) { playSequentially(items.toArray(new Animator[0])); }

    public Builder play(Animator anim) {
        steps.add(new ArrayList<>(List.of(anim)));
        return new Builder(anim);
    }

    public ArrayList<Animator> getChildAnimations() {
        ArrayList<Animator> all = new ArrayList<>();
        steps.forEach(all::addAll);
        return all;
    }

    @Override public long getStartDelay() { return startDelay; }
    @Override public void setStartDelay(long startDelay) { this.startDelay = startDelay; }

    @Override
    public AnimatorSet setDuration(long duration) {
        this.duration = duration;
        return this;
    }

    @Override public long getDuration() { return duration; }
    @Override public void setInterpolator(TimeInterpolator value) { interpolator = value; }
    @Override public boolean isRunning() { return running; }

    @Override
    public void start() {
        running = true;
        tellStart();
        run(0);
    }

    private void run(int step) {
        if (!running) {
            return;
        }
        if (step >= steps.size()) {
            running = false;
            tellEnd();
            return;
        }
        List<Animator> group = steps.get(step);
        int[] left = {group.size()};
        for (Animator animator : new ArrayList<>(group)) {
            if (duration >= 0L) {
                animator.setDuration(duration);
            }
            if (interpolator != null) {
                animator.setInterpolator(interpolator);
            }
            if (step == 0 && startDelay > 0L) {
                animator.setStartDelay(animator.getStartDelay() + startDelay);
            }
            animator.addListener(new AnimatorListenerAdapter() {
                @Override
                public void onAnimationEnd(Animator animation) {
                    animation.removeListener(this);
                    left[0]--;
                    if (left[0] == 0) {
                        run(step + 1);
                    }
                }
            });
            animator.start();
        }
    }

    @Override
    public void cancel() {
        if (running) {
            running = false;
            getChildAnimations().forEach(Animator::cancel);
            tellCancel();
            tellEnd();
        }
    }

    @Override public void end() { getChildAnimations().forEach(Animator::end); }
}
