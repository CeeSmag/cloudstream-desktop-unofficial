package android.webkit;

/** Why a page could not be shown, for {@link WebViewClient#onReceivedError}. */
@android.annotation.Implemented
public abstract class WebResourceError {
    public abstract int getErrorCode();

    public abstract CharSequence getDescription();
}
