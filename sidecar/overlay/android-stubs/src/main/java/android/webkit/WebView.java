package android.webkit;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.util.DisplayMetrics;
import android.view.Gravity;
import android.widget.AbsoluteLayout;
import android.widget.TextView;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.BiConsumer;

/**
 * Overlay of the pinned reference {@code WebView} stub following Android's class hierarchy
 * ({@code WebView -> AbsoluteLayout -> ViewGroup -> View}), keeping a persistent {@link WebSettings}
 * instance, load progress/URL state, {@link WebChromeClient}, and registered JS interfaces.
 *
 * <p>The page itself is shown by the app over the place of this view ({@link DesktopWebHost}); the
 * view knows of it what the browser tells ({@code setDesktop...}).
 */
@android.annotation.Stub
public class WebView extends AbsoluteLayout {
    /** Hears of the addresses that are loaded while there is no {@link #desktopHost}. */
    public static volatile BiConsumer<WebView, String> loadUrlHandler = null;
    public static volatile DesktopWebHost desktopHost = null;
    private static final float DEFAULT_HEIGHT_DP = 480f;
    private static volatile boolean webContentsDebuggingEnabled = false;

    /** Hears how many times a searched text was found; the desktop WebView finds nothing. */
    public interface FindListener {
        void onFindResultReceived(int activeMatchOrdinal, int numberOfMatches, boolean isDoneCounting);
    }

    /** Carries the new view back from {@link WebChromeClient#onCreateWindow}. */
    public class WebViewTransport {
        private WebView view;

        public synchronized void setWebView(WebView webview) { view = webview; }
        public synchronized WebView getWebView() { return view; }
    }

    private final WebSettings settings = new WebSettings();
    private final ConcurrentHashMap<String, Object> javascriptInterfaces = new ConcurrentHashMap<>();
    private volatile WebViewClient webViewClient = null;
    private volatile WebChromeClient webChromeClient = null;
    private volatile DownloadListener downloadListener;
    private volatile String currentUrl = null;
    private volatile String currentTitle = null;
    private volatile int progress = 0;
    private volatile Map<String, String> lastAdditionalHttpHeaders = Collections.emptyMap();
    private volatile boolean hasBack = false;
    private volatile boolean hasForward = false;
    private TextView note;

    public WebView(Context context) {
        super(context);
        setWillNotDraw(false);
    }

    public WebView(Context context, Object attrs) {
        super(context, attrs);
        setWillNotDraw(false);
    }

    public WebView(Context context, Object attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
        setWillNotDraw(false);
    }

    public WebSettings getSettings() {
        return settings;
    }

    public void loadUrl(String url) {
        loadUrl(url, null);
    }

    public void loadUrl(String url, Map<String, String> additionalHttpHeaders) {
        if (url == null) {
            return;
        }
        DesktopWebHost host = desktopHost;
        if (startsWith(url, "javascript:")) {
            evaluateJavascript(percentDecoded(url.substring("javascript:".length())), null);
            return;
        }
        this.currentUrl = url;
        this.progress = 0;
        this.lastAdditionalHttpHeaders = copyHeaders(additionalHttpHeaders);
        BiConsumer<WebView, String> handler = loadUrlHandler;
        if (host == null) {
            if (handler != null) {
                handler.accept(this, url);
            }
        } else if (startsWith(url, "data:")) {
            host.showHtml(this, null, dataOf(url));
        } else if (startsWith(url, "about:")) {
            host.showHtml(this, null, "");
        } else {
            host.load(this, url, lastAdditionalHttpHeaders);
        }
    }

    public void loadData(String data, String mimeType, String encoding) {
        if (data == null) {
            return;
        }
        String mime = mimeType != null ? mimeType : "text/html";
        String kind = "base64".equalsIgnoreCase(encoding) ? ";base64" : ";charset=" + (encoding != null ? encoding : "utf-8");
        loadUrl("data:" + mime + kind + "," + data);
    }

    public void loadDataWithBaseURL(
        String baseUrl,
        String data,
        String mimeType,
        String encoding,
        String historyUrl
    ) {
        String html = data != null ? data : "";
        DesktopWebHost host = desktopHost;
        if (host == null) {
            loadUrl(baseUrl != null ? baseUrl : "data:text/html," + html);
            return;
        }
        this.currentUrl = historyUrl != null ? historyUrl : "about:blank";
        this.progress = 0;
        host.showHtml(this, baseUrl, html);
    }

    /** What a {@code data:} address holds. */
    private static String dataOf(String url) {
        int comma = url.indexOf(',');
        String data = url.substring(comma + 1);
        if (comma < 0 || !url.substring(0, comma).toLowerCase(java.util.Locale.ROOT).endsWith(";base64")) {
            return percentDecoded(data);
        }
        try {
            return new String(Base64.getMimeDecoder().decode(percentDecoded(data)), StandardCharsets.UTF_8);
        } catch (IllegalArgumentException damaged) {
            return "";
        }
    }

    private static String percentDecoded(String text) {
        try {
            return URLDecoder.decode(text.replace("+", "%2B"), StandardCharsets.UTF_8);
        } catch (IllegalArgumentException plain) {
            return text; // a lone % in a page that was never encoded
        }
    }

    private static boolean startsWith(String url, String scheme) {
        return url.regionMatches(true, 0, scheme, 0, scheme.length());
    }

    public void postUrl(String url, byte[] postData) {
        loadUrl(url);
    }

    public int getProgress() {
        return progress;
    }

    public void clearCache(boolean includeDiskFiles) {}

    public void clearHistory() {}

    public void setFindListener(FindListener listener) {}
    public void findAllAsync(String find) {}
    public void findNext(boolean forward) {}
    public void clearMatches() {}
    public float getScale() { return getResources().getDisplayMetrics().density; }

    public boolean canGoBack() {
        return hasBack;
    }

    public void goBack() {
        act("back");
    }

    public boolean canGoForward() {
        return hasForward;
    }

    public void goForward() {
        act("forward");
    }

    private void act(String action) {
        DesktopWebHost host = desktopHost;
        if (host != null) {
            host.act(this, action);
        }
    }

    public String getUrl() {
        return currentUrl;
    }

    public String getOriginalUrl() {
        return currentUrl;
    }

    public String getTitle() {
        return currentTitle;
    }

    public void setWebViewClient(WebViewClient client) {
        this.webViewClient = client;
    }

    public WebViewClient getWebViewClient() {
        return this.webViewClient;
    }

    public void setWebChromeClient(WebChromeClient client) {
        this.webChromeClient = client;
    }

    public WebChromeClient getWebChromeClient() {
        return this.webChromeClient;
    }

    /** Kept like Android; the desktop WebView downloads nothing, so the listener is never called. */
    public void setDownloadListener(DownloadListener listener) {
        this.downloadListener = listener;
    }

    public void addJavascriptInterface(Object object, String name) {
        if (object != null && name != null) {
            javascriptInterfaces.put(name, object);
        }
    }

    /** The objects pages may call, by the names they have there. Desktop only. */
    public Map<String, Object> getDesktopInterfaces() {
        return Collections.unmodifiableMap(javascriptInterfaces);
    }

    public void removeJavascriptInterface(String name) {
        if (name != null) {
            javascriptInterfaces.remove(name);
        }
    }

    public void evaluateJavascript(String script, ValueCallback<String> resultCallback) {
        DesktopWebHost host = desktopHost;
        if (host != null) {
            host.evaluate(this, script, resultCallback);
        } else if (resultCallback != null) {
            resultCallback.onReceiveValue(null);
        }
    }

    public void stopLoading() {
        this.progress = 0;
        act("stop");
    }

    public void reload() {
        if (desktopHost != null) {
            act("reload");
            return;
        }
        String url = this.currentUrl;
        if (url != null) {
            loadUrl(url, this.lastAdditionalHttpHeaders);
        }
    }

    public void onPause() {}

    public void onResume() {}

    public void pauseTimers() {}

    public void resumeTimers() {}

    public void destroy() {
        DesktopWebHost host = desktopHost;
        if (host != null) {
            host.destroy(this);
        }
        this.hasBack = false;
        this.hasForward = false;
        this.progress = 0;
        this.currentUrl = null;
        this.currentTitle = null;
        this.lastAdditionalHttpHeaders = Collections.emptyMap();
        this.javascriptInterfaces.clear();
        removeAllViews();
    }

    public static void setWebContentsDebuggingEnabled(boolean enabled) {
        webContentsDebuggingEnabled = enabled;
    }

    @Override
    public void setLayerType(int layerType, android.graphics.Paint paint) {
        super.setLayerType(layerType, paint);
    }

    @Override
    public int getLayerType() {
        return super.getLayerType();
    }

    /** Android takes the height of the page then, which is not known here: as much as there is. */
    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec);
        DisplayMetrics screen = getResources().getDisplayMetrics();
        setMeasuredDimension(
            sideOf(widthMeasureSpec, screen.widthPixels),
            sideOf(heightMeasureSpec, Math.round(DEFAULT_HEIGHT_DP * screen.density)));
    }

    private static int sideOf(int spec, int otherwise) {
        return MeasureSpec.getMode(spec) == MeasureSpec.UNSPECIFIED ? otherwise : MeasureSpec.getSize(spec);
    }

    /** What is seen until the browser shows the page. */
    @Override
    protected void onDraw(Canvas canvas) {
        if (getBackground() == null) {
            canvas.drawColor(Color.WHITE);
        }
    }

    public final void setDesktopUrl(String url) { this.currentUrl = url; }

    public final void setDesktopTitle(String title) { this.currentTitle = title; }

    public final void setDesktopProgress(int percent) { this.progress = percent; }

    public final void setDesktopHistory(boolean back, boolean forward) {
        this.hasBack = back;
        this.hasForward = forward;
    }

    /** Says in place of the page why there is none; null takes it away again. */
    public final void setDesktopNote(String text) {
        if (note != null) {
            removeView(note);
            note = null;
        }
        if (text != null) {
            note = new TextView(getContext());
            note.setText(text);
            note.setTextColor(Color.DKGRAY);
            note.setGravity(Gravity.CENTER);
            int whole = LayoutParams.MATCH_PARENT;
            addView(note, new LayoutParams(whole, whole, 0, 0));
        }
    }

    private static Map<String, String> copyHeaders(Map<String, String> headers) {
        if (headers == null || headers.isEmpty()) {
            return Collections.emptyMap();
        }
        return Collections.unmodifiableMap(new LinkedHashMap<>(headers));
    }
}
