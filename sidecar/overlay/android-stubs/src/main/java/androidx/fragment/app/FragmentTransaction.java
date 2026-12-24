package androidx.fragment.app;

import android.os.DesktopMainThread;
import android.view.View;
import java.util.ArrayList;
import java.util.List;

/** Overlay of the pinned stub: changes to a manager's fragments that happen together when committed. */
@android.annotation.Implemented
public abstract class FragmentTransaction {
    public static final int TRANSIT_NONE = 0;
    public static final int TRANSIT_FRAGMENT_OPEN = 4097;
    public static final int TRANSIT_FRAGMENT_CLOSE = 8194;
    public static final int TRANSIT_FRAGMENT_FADE = 4099;

    private final FragmentManager manager;
    /** Each does its part and adds what would undo it. */
    private final List<java.util.function.Consumer<List<Runnable>>> steps = new ArrayList<>();
    private final List<Runnable> afterwards = new ArrayList<>();
    private boolean remembered = false;
    private boolean committed = false;

    /** Kept from the pinned stub: changes to the app's own activity. */
    public FragmentTransaction() {
        this(((FragmentActivity) android.content.DesktopContextProvider.INSTANCE.getContext()).getSupportFragmentManager());
    }

    FragmentTransaction(FragmentManager manager) {
        this.manager = manager;
    }

    public FragmentTransaction add(int containerViewId, Fragment fragment, String tag) {
        steps.add(undo -> {
            manager.add(fragment, containerViewId, tag);
            undo.add(() -> manager.remove(fragment));
        });
        return this;
    }

    public FragmentTransaction add(int containerViewId, Fragment fragment) { return add(containerViewId, fragment, null); }
    public FragmentTransaction add(Fragment fragment, String tag) { return add(0, fragment, tag); }

    public FragmentTransaction replace(int containerViewId, Fragment fragment, String tag) {
        steps.add(undo -> {
            for (Fragment old : manager.inContainer(containerViewId)) {
                manager.remove(old);
                undo.add(() -> manager.add(old, containerViewId, old.getTag()));
            }
        });
        return add(containerViewId, fragment, tag);
    }

    public FragmentTransaction replace(int containerViewId, Fragment fragment) { return replace(containerViewId, fragment, null); }

    public FragmentTransaction remove(Fragment fragment) {
        steps.add(undo -> {
            manager.remove(fragment);
            undo.add(() -> manager.add(fragment, fragment.getId(), fragment.getTag()));
        });
        return this;
    }

    private FragmentTransaction show(Fragment fragment, boolean shown) {
        steps.add(undo -> {
            fragment.setShown(shown);
            undo.add(() -> fragment.setShown(!shown));
        });
        return this;
    }

    public FragmentTransaction hide(Fragment fragment) { return show(fragment, false); }
    public FragmentTransaction show(Fragment fragment) { return show(fragment, true); }
    public FragmentTransaction detach(Fragment fragment) { return hide(fragment); }
    public FragmentTransaction attach(Fragment fragment) { return show(fragment); }

    public FragmentTransaction addToBackStack(String name) {
        remembered = true;
        return this;
    }

    public FragmentTransaction disallowAddToBackStack() { return this; }
    public FragmentTransaction setTransition(int transition) { return this; }
    public FragmentTransaction setCustomAnimations(int enter, int exit) { return this; }
    public FragmentTransaction setCustomAnimations(int enter, int exit, int popEnter, int popExit) { return this; }
    public FragmentTransaction setReorderingAllowed(boolean reorderingAllowed) { return this; }
    public FragmentTransaction setPrimaryNavigationFragment(Fragment fragment) { return this; }
    public FragmentTransaction addSharedElement(View sharedElement, String name) { return this; }
    public boolean isEmpty() { return steps.isEmpty(); }

    public FragmentTransaction runOnCommit(Runnable runnable) {
        afterwards.add(runnable);
        return this;
    }

    /** On Android's main thread the change happens a moment later; so it does here. */
    public int commit() {
        begin();
        DesktopMainThread.later(this::run);
        return -1;
    }

    public int commitAllowingStateLoss() { return commit(); }

    public void commitNow() {
        begin();
        DesktopMainThread.runOrWait(this::run);
    }

    public void commitNowAllowingStateLoss() { commitNow(); }

    private void begin() {
        if (committed) {
            throw new IllegalStateException("commit already called");
        }
        committed = true;
    }

    private void run() {
        List<Runnable> undo = new ArrayList<>();
        steps.forEach(step -> step.accept(undo));
        if (remembered) {
            manager.remember(undo);
        }
        afterwards.forEach(Runnable::run);
    }
}
