package android.content;

/**
 * Sandboxed in-memory Android `ClipboardManager` stub. Never reads the host OS clipboard on its
 * own; the trusted desktop host pushes text explicitly only when the user invokes Paste.
 */
@android.annotation.Stub
public class ClipboardManager {
    private static volatile ClipData sPrimaryClip = null;

    public ClipData getPrimaryClip() {
        return sPrimaryClip;
    }

    public void setPrimaryClip(ClipData clip) {
        sPrimaryClip = clip;
    }

    public boolean hasPrimaryClip() {
        return sPrimaryClip != null;
    }

    public void clearPrimaryClip() {
        sPrimaryClip = null;
    }

    /** Host-only helper invoked when the user explicitly clicks Paste or presses Ctrl+V. */
    public static void setHostInjectedText(String text) {
        sPrimaryClip = text != null ? ClipData.newPlainText("paste", text) : null;
    }
}
