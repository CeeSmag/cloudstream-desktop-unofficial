package android.content;

import android.net.Uri;

/**
 * Overlay of the pinned stub: also keeps what is put into it, and knows whether it starts the app
 * itself again.
 */
@android.annotation.Implemented
public class Intent {
    public static final String ACTION_MAIN = "android.intent.action.MAIN";
    public static final String ACTION_SEND = "android.intent.action.SEND";
    public static final int FLAG_ACTIVITY_NEW_TASK = 0x10000000;
    public static final int FLAG_ACTIVITY_CLEAR_TASK = 0x00008000;
    public static final int FLAG_ACTIVITY_CLEAR_TOP = 0x04000000;

    public static final String ACTION_VIEW = "android.intent.action.VIEW";

    private String action;
    private Uri data;
    private int flags = 0;
    private boolean appStart = false;
    private final java.util.Map<String, Object> extras = new java.util.HashMap<>();
    private ComponentName component;

    public Intent() {
        this.action = null;
        this.data = null;
    }

    public Intent(String action) {
        this.action = action;
        this.data = null;
    }

    public Intent(String action, Uri data) {
        this.action = action;
        this.data = data;
    }

    public Intent putExtra(String name, String value) {
        extras.put(name, value);
        return this;
    }

    public Intent putExtra(String name, boolean value) {
        extras.put(name, value);
        return this;
    }

    public Intent putExtra(String name, int value) {
        extras.put(name, value);
        return this;
    }

    public Intent addFlags(int flags) {
        this.flags |= flags;
        return this;
    }

    public Intent setFlags(int flags) {
        this.flags = flags;
        return this;
    }

    public static Intent makeRestartActivityTask(ComponentName mainActivity) {
        Intent intent = new Intent(ACTION_MAIN);
        intent.setComponent(mainActivity);
        intent.appStart = true;
        return intent;
    }

    public String getAction() {
        return action;
    }

    public Uri getData() {
        return data;
    }

    public ComponentName getComponent() {
        return component;
    }

    public Intent setComponent(ComponentName component) {
        this.component = component;
        return this;
    }

    /** Desktop: the intent that starts this app, which {@code PackageManager} hands out. */
    public static Intent appStart(String packageName) {
        return makeRestartActivityTask(new ComponentName(packageName, packageName + ".MainActivity"));
    }

    /** Desktop: whether starting this means starting the app again. */
    public boolean isAppStart() { return appStart; }

    public Intent setAction(String action) {
        this.action = action;
        return this;
    }

    public Intent setData(Uri data) {
        this.data = data;
        return this;
    }

    public Intent setType(String type) { return this; }
    public Intent setPackage(String packageName) { return this; }
    public Intent addCategory(String category) { return this; }
    public int getFlags() { return flags; }

    public String getDataString() { return data != null ? data.toString() : null; }

    public String getStringExtra(String name) {
        Object value = extras.get(name);
        return value instanceof String ? (String) value : null;
    }

    public boolean getBooleanExtra(String name, boolean defaultValue) {
        Object value = extras.get(name);
        return value instanceof Boolean ? (Boolean) value : defaultValue;
    }

    public int getIntExtra(String name, int defaultValue) {
        Object value = extras.get(name);
        return value instanceof Integer ? (Integer) value : defaultValue;
    }

    public boolean hasExtra(String name) { return extras.containsKey(name); }

    public static Intent createChooser(Intent target, CharSequence title) { return target; }
}
