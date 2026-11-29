package android.webkit;

/** Android's {@code DownloadListener}: plugins pass one to {@link WebView#setDownloadListener}. */
@android.annotation.Implemented
public interface DownloadListener {
    void onDownloadStart(String url, String userAgent, String contentDisposition, String mimetype,
            long contentLength);
}
