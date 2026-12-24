package androidx.appcompat.app;

import androidx.fragment.app.FragmentActivity;
import java.io.File;

/** Overlay of the pinned stub: the activity type plugins ask their context to be. */
@android.annotation.Implemented
public class AppCompatActivity extends FragmentActivity {
    public AppCompatActivity() {}

    public AppCompatActivity(File baseDir) {
        super(baseDir);
    }

    public boolean supportRequestWindowFeature(int featureId) { return requestWindowFeature(featureId); }
    public Object getSupportActionBar() { return null; }
}
