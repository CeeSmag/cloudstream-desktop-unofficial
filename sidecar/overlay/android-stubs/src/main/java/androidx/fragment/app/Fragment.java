package androidx.fragment.app;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.content.res.Resources;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import androidx.lifecycle.Lifecycle;
import androidx.lifecycle.LifecycleOwner;
import androidx.lifecycle.LifecycleRegistry;

/**
 * Overlay of the pinned stub: a part of a screen that is made, shown and thrown away in AndroidX's
 * order, and that knows the activity it is in.
 */
@android.annotation.Implemented
public class Fragment implements LifecycleOwner {
    private LifecycleRegistry lifecycle = LifecycleRegistry.createUnsafe(this);
    private ViewOwner viewOwner;
    private FragmentManager manager;
    private FragmentManager children;
    private volatile View view;
    private Bundle arguments;
    private volatile boolean added = false;
    private volatile String tag;
    private int id = 0;
    private boolean hidden = false;

    public Fragment() {}

    public Fragment(int contentLayoutId) {
        layoutId = contentLayoutId;
    }

    private int layoutId = 0;

    /** The life of the view, which ends before the fragment's. */
    private static final class ViewOwner implements LifecycleOwner {
        private final LifecycleRegistry registry = LifecycleRegistry.createUnsafe(this);

        @Override public Lifecycle getLifecycle() { return registry; }
    }

    // ---- what plugins ask it ----

    @Override public Lifecycle getLifecycle() { return lifecycle; }

    public LifecycleOwner getViewLifecycleOwner() {
        if (viewOwner == null) {
            throw new IllegalStateException("Can't access the Fragment View's LifecycleOwner when getView() is null "
                + "i.e., before onCreateView() or after onDestroyView()");
        }
        return viewOwner;
    }

    public void setArguments(Bundle args) { arguments = args; }
    public final Bundle getArguments() { return arguments; }

    public final Bundle requireArguments() {
        if (arguments == null) {
            throw new IllegalStateException("Fragment " + this + " does not have any arguments.");
        }
        return arguments;
    }

    /** The activity it is in; before it is in one, the app's: plugins ask that early. */
    private FragmentActivity host() {
        return manager != null ? manager.activity()
            : (FragmentActivity) android.content.DesktopContextProvider.INSTANCE.getContext();
    }

    public Context getContext() { return host(); }
    public final Context requireContext() { return getContext(); }
    public final FragmentActivity getActivity() { return host(); }
    public final FragmentActivity requireActivity() { return host(); }
    public final boolean isAdded() { return added; }
    public final boolean isDetached() { return !added; }
    public final boolean isRemoving() { return false; }
    public final boolean isHidden() { return hidden; }
    public final boolean isVisible() { return added && !hidden && view != null; }
    public final boolean isResumed() { return lifecycle.getCurrentState() == Lifecycle.State.RESUMED; }
    public final boolean isStateSaved() { return false; }
    public final String getTag() { return tag; }
    public final int getId() { return id; }
    public final Fragment getParentFragment() { return manager != null ? manager.parent() : null; }
    public final LayoutInflater getLayoutInflater() { return LayoutInflater.from(getContext()); }
    public final Resources getResources() { return getContext().getResources(); }
    public final String getString(int resId) { return getResources().getString(resId); }
    public final String getString(int resId, Object... formatArgs) { return getResources().getString(resId, formatArgs); }
    public final CharSequence getText(int resId) { return getResources().getText(resId); }
    public void startActivity(Intent intent) { startActivity(intent, null); }

    public void startActivity(Intent intent, Bundle options) {
        if (intent != null) {
            getContext().startActivity(intent);
        }
    }

    public void startActivityForResult(Intent intent, int requestCode) { startActivity(intent); }
    public View getView() { return view; }

    public final View requireView() {
        View current = view;
        if (current == null) {
            throw new IllegalStateException("Fragment " + this + " did not return a View from onCreateView() "
                + "or this was called before onCreateView().");
        }
        return current;
    }

    public final FragmentManager getChildFragmentManager() {
        if (children == null) {
            children = new FragmentManager(host(), this) {};
        }
        return children;
    }

    public final FragmentManager getParentFragmentManager() {
        return manager != null ? manager : host().getSupportFragmentManager();
    }

    public final FragmentManager getFragmentManager() { return getParentFragmentManager(); }
    public final FragmentManager requireFragmentManager() { return getParentFragmentManager(); }
    public void setRetainInstance(boolean retain) {}
    public void setHasOptionsMenu(boolean hasMenu) {}
    public void setMenuVisibility(boolean menuVisible) {}
    public void setUserVisibleHint(boolean isVisibleToUser) {}
    public void setEnterTransition(Object transition) {}
    public void setExitTransition(Object transition) {}

    // ---- what plugins override ----

    public void onAttach(Context context) {}
    public void onAttach(Activity activity) {}
    public void onCreate(Bundle savedInstanceState) {}

    public View onCreateView(LayoutInflater inflater, ViewGroup container, Bundle savedInstanceState) {
        return layoutId != 0 ? inflater.inflate(layoutId, container, false) : null;
    }

    public void onViewCreated(View view, Bundle savedInstanceState) {}
    public void onActivityCreated(Bundle savedInstanceState) {}
    public void onViewStateRestored(Bundle savedInstanceState) {}
    public void onStart() {}
    public void onResume() {}
    public void onPause() {}
    public void onStop() {}
    public void onSaveInstanceState(Bundle outState) {}
    public void onConfigurationChanged(Configuration newConfig) {}
    public void onLowMemory() {}
    public void onDestroyView() {}
    public void onDestroy() {}
    public void onDetach() {}
    public void onHiddenChanged(boolean hidden) {}
    public LayoutInflater onGetLayoutInflater(Bundle savedInstanceState) { return getLayoutInflater(); }

    // ---- its life; main thread only ----

    final void enter(FragmentManager manager, int containerId, String tag) {
        this.manager = manager;
        this.tag = tag;
        id = containerId;
        added = true;
        if (lifecycle.getCurrentState() == Lifecycle.State.DESTROYED) {
            lifecycle = LifecycleRegistry.createUnsafe(this);
        }
        try {
            attachAndCreate();
            createView(manager.container(containerId));
            start();
        } catch (RuntimeException | Error mistake) {
            // On Android the app would close; here only this screen does.
            manager.remove(this);
            throw mistake;
        }
    }

    private void attachAndCreate() {
        manager.tell(cb -> cb.onFragmentPreAttached(manager, this, getContext()));
        onAttach(getContext());
        onAttach((Activity) host());
        manager.tell(cb -> cb.onFragmentAttached(manager, this, getContext()));
        manager.tell(cb -> cb.onFragmentPreCreated(manager, this, null));
        lifecycle.setCurrentState(Lifecycle.State.CREATED);
        onCreate(null);
        manager.tell(cb -> cb.onFragmentCreated(manager, this, null));
    }

    private void createView(ViewGroup container) {
        LayoutInflater inflater = onGetLayoutInflater(null);
        viewOwner = new ViewOwner();
        view = onCreateView(inflater, container, null);
        if (view != null) {
            viewOwner.registry.setCurrentState(Lifecycle.State.CREATED);
            if (container != null && view.getParent() == null) {
                container.addView(view);
            }
            onViewCreated(view, null);
            manager.tell(cb -> cb.onFragmentViewCreated(manager, this, view, null));
        }
        onActivityCreated(null);
        placeView();
        onViewStateRestored(null);
        manager.tell(cb -> cb.onFragmentActivityCreated(manager, this, null));
    }

    /** For {@link DialogFragment}: puts the view into the dialog. */
    void placeView() {}

    private void start() {
        onStart();
        lifecycle.setCurrentState(Lifecycle.State.STARTED);
        viewOwner.registry.setCurrentState(Lifecycle.State.STARTED);
        manager.tell(cb -> cb.onFragmentStarted(manager, this));
        onResume();
        lifecycle.setCurrentState(Lifecycle.State.RESUMED);
        viewOwner.registry.setCurrentState(Lifecycle.State.RESUMED);
        manager.tell(cb -> cb.onFragmentResumed(manager, this));
    }

    final void leave() {
        if (children != null) {
            children.removeAll();
        }
        Lifecycle.State reached = lifecycle.getCurrentState();
        if (reached.isAtLeast(Lifecycle.State.STARTED)) {
            lifecycle.setCurrentState(Lifecycle.State.STARTED);
            onPause();
            manager.tell(cb -> cb.onFragmentPaused(manager, this));
            lifecycle.setCurrentState(Lifecycle.State.CREATED);
            onStop();
            manager.tell(cb -> cb.onFragmentStopped(manager, this));
        }
        if (viewOwner != null) {
            endView();
        }
        if (reached.isAtLeast(Lifecycle.State.CREATED)) {
            lifecycle.setCurrentState(Lifecycle.State.DESTROYED);
            onDestroy();
            manager.tell(cb -> cb.onFragmentDestroyed(manager, this));
        }
        added = false;
        onDetach();
        manager.tell(cb -> cb.onFragmentDetached(manager, this));
        manager = null;
    }

    private void endView() {
        if (viewOwner.registry.getCurrentState().isAtLeast(Lifecycle.State.CREATED)) {
            viewOwner.registry.setCurrentState(Lifecycle.State.DESTROYED);
        }
        onDestroyView();
        manager.tell(cb -> cb.onFragmentViewDestroyed(manager, this));
        View old = view;
        if (old != null && old.getParent() instanceof ViewGroup) {
            ((ViewGroup) old.getParent()).removeView(old);
        }
        view = null;
        viewOwner = null;
    }

    final void setShown(boolean shown) {
        hidden = !shown;
        if (view != null) {
            view.setVisibility(shown ? View.VISIBLE : View.GONE);
        }
        onHiddenChanged(hidden);
    }
}
