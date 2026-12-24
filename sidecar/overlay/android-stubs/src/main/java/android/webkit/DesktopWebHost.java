package android.webkit;

import java.util.Map;

/**
 * Where web views show real pages: a browser the app opens over the settings of a plugin. There is
 * one only while such settings are open; without it a {@link WebView} loads nothing. Desktop only.
 */
public interface DesktopWebHost {
    void load(WebView view, String url, Map<String, String> headers);

    /** Shows the plugin's own page, under {@code baseUrl} unless that is null. */
    void showHtml(WebView view, String baseUrl, String html);

    void evaluate(WebView view, String script, ValueCallback<String> callback);

    /** {@code stop}, {@code reload}, {@code back} or {@code forward}. */
    void act(WebView view, String action);

    void destroy(WebView view);

    /** Deletes what pages stored, except their cookies. */
    void clearStorage();
}
