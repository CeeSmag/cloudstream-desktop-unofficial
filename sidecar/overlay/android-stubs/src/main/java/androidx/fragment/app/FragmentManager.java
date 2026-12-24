package androidx.fragment.app;

import android.os.DesktopMainThread;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * Overlay of the pinned stub: keeps the fragments of an activity (or of another fragment) and takes
 * each through its life in AndroidX's order. Changes run on the main thread, one after the other.
 */
@android.annotation.Implemented
public abstract class FragmentManager {
    public abstract static class FragmentLifecycleCallbacks {
        public void onFragmentPreAttached(FragmentManager fm, Fragment f, android.content.Context context) {}
        public void onFragmentAttached(FragmentManager fm, Fragment f, android.content.Context context) {}
        public void onFragmentPreCreated(FragmentManager fm, Fragment f, Bundle savedInstanceState) {}
        public void onFragmentCreated(FragmentManager fm, Fragment f, Bundle savedInstanceState) {}
        public void onFragmentActivityCreated(FragmentManager fm, Fragment f, Bundle savedInstanceState) {}
        public void onFragmentViewCreated(FragmentManager fm, Fragment f, View v, Bundle savedInstanceState) {}
        public void onFragmentStarted(FragmentManager fm, Fragment f) {}
        public void onFragmentResumed(FragmentManager fm, Fragment f) {}
        public void onFragmentPaused(FragmentManager fm, Fragment f) {}
        public void onFragmentStopped(FragmentManager fm, Fragment f) {}
        public void onFragmentSaveInstanceState(FragmentManager fm, Fragment f, Bundle outState) {}
        public void onFragmentViewDestroyed(FragmentManager fm, Fragment f) {}
        public void onFragmentDestroyed(FragmentManager fm, Fragment f) {}
        public void onFragmentDetached(FragmentManager fm, Fragment f) {}
    }

    /** One of {@link FragmentLifecycleCallbacks}' moments. */
    interface Moment {
        void tell(FragmentLifecycleCallbacks callbacks);
    }

    private final FragmentActivity activity;
    private final Fragment parent;
    private final List<Fragment> added = new CopyOnWriteArrayList<>();
    private final List<FragmentLifecycleCallbacks> callbacks = new CopyOnWriteArrayList<>();
    /** What each {@code addToBackStack} would undo, the newest last. Main thread only. */
    private final List<List<Runnable>> backStack = new ArrayList<>();

    /** Kept from the pinned stub: fragments of the app's own activity. */
    public FragmentManager() {
        this(null, null);
    }

    FragmentManager(FragmentActivity activity) {
        this(activity, null);
    }

    FragmentManager(FragmentActivity activity, Fragment parent) {
        this.activity = activity;
        this.parent = parent;
    }

    final FragmentActivity activity() {
        return activity != null ? activity : (FragmentActivity) android.content.DesktopContextProvider.INSTANCE.getContext();
    }

    final Fragment parent() { return parent; }
    public FragmentTransaction beginTransaction() { return new FragmentTransaction(this) {}; }
    public List<Fragment> getFragments() { return new ArrayList<>(added); }

    public Fragment findFragmentByTag(String tag) {
        for (int i = added.size() - 1; i >= 0 && tag != null; i--) {
            if (tag.equals(added.get(i).getTag())) {
                return added.get(i);
            }
        }
        return null;
    }

    public Fragment findFragmentById(int id) {
        for (int i = added.size() - 1; i >= 0; i--) {
            if (added.get(i).getId() == id) {
                return added.get(i);
            }
        }
        return null;
    }

    /** Everything that waits is on the main thread's queue already; a caller on it sees it done next. */
    public boolean executePendingTransactions() { return false; }
    public boolean isDestroyed() { return false; }
    public boolean isStateSaved() { return false; }
    public int getBackStackEntryCount() { return backStack.size(); }
    public void popBackStack() { DesktopMainThread.later(this::popBackStackImmediate); }
    public void popBackStack(String name, int flags) { popBackStack(); }

    public boolean popBackStackImmediate() {
        if (backStack.isEmpty()) {
            return false;
        }
        List<Runnable> undo = backStack.remove(backStack.size() - 1);
        for (int i = undo.size() - 1; i >= 0; i--) {
            undo.get(i).run();
        }
        return true;
    }

    final void remember(List<Runnable> undo) { backStack.add(undo); }

    public void registerFragmentLifecycleCallbacks(FragmentLifecycleCallbacks cb, boolean recursive) { callbacks.add(cb); }
    public void unregisterFragmentLifecycleCallbacks(FragmentLifecycleCallbacks cb) { callbacks.remove(cb); }

    final void tell(Moment moment) {
        for (FragmentLifecycleCallbacks callback : callbacks) {
            moment.tell(callback);
        }
    }

    // ---- what a transaction does; main thread only ----

    /** Where a fragment's view goes: the view of that number here, else the activity's own screen. */
    final ViewGroup container(int id) {
        if (id == 0) {
            return null;
        }
        View found = parent != null && parent.getView() != null ? parent.getView().findViewById(id) : null;
        found = found != null ? found : activity().findViewById(id);
        return found instanceof ViewGroup ? (ViewGroup) found : activity().getWindow().getContentParent();
    }

    final void add(Fragment fragment, int containerId, String tag) {
        if (added.contains(fragment)) {
            throw new IllegalStateException("Fragment already added: " + fragment.getClass().getSimpleName());
        }
        added.add(fragment);
        fragment.enter(this, containerId, tag);
    }

    final void remove(Fragment fragment) {
        if (added.remove(fragment)) {
            fragment.leave();
        }
    }

    final void removeAll() {
        for (int i = added.size() - 1; i >= 0; i--) {
            remove(added.get(i));
        }
    }

    final List<Fragment> inContainer(int id) {
        List<Fragment> inside = new ArrayList<>(added);
        inside.removeIf(fragment -> fragment.getId() != id);
        return inside;
    }
}
