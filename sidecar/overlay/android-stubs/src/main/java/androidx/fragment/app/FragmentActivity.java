package androidx.fragment.app;

import android.app.Activity;
import androidx.lifecycle.Lifecycle;
import androidx.lifecycle.LifecycleOwner;
import androidx.lifecycle.LifecycleRegistry;
import java.io.File;

/** Overlay of the pinned stub: an activity with fragments of its own that is always in use. */
@android.annotation.Implemented
public class FragmentActivity extends Activity implements LifecycleOwner {
    private final FragmentManager fragments = new FragmentManager(this) {};
    /** Any thread may ask for it, so it does not insist on the main one. */
    private final LifecycleRegistry lifecycle = LifecycleRegistry.createUnsafe(this);

    public FragmentActivity() {
        this(null);
    }

    public FragmentActivity(File baseDir) {
        super(baseDir);
        lifecycle.setCurrentState(Lifecycle.State.RESUMED);
    }

    public FragmentManager getSupportFragmentManager() { return fragments; }
    @Override public Lifecycle getLifecycle() { return lifecycle; }
}
