package com.lagradost.cloudstream3.network

import com.lagradost.api.Log
import com.lagradost.cloudstream3.mvvm.debugException
import com.lagradost.cloudstream3.mvvm.logError
import com.lagradost.nicehttp.requestCreator
import kotlinx.coroutines.runBlocking
import okhttp3.Interceptor
import okhttp3.Request
import okhttp3.Response
import java.util.concurrent.atomic.AtomicReference

/** Parameters passed from [WebViewResolver] to the desktop [PageResolveBackend]. */
data class PageResolveSpec(
    val request: Request,
    val interceptUrl: Regex,
    val additionalUrls: List<Regex>,
    val userAgent: String?,
    val useOkhttp: Boolean,
    val script: String?,
    val scriptCallback: ((String) -> Unit)?,
    val timeoutMs: Long,
)

/** Outcome returned by [PageResolveBackend.resolve]. */
data class PageResolveOutcome(
    val fixedRequest: Request?,
    val extraRequests: List<Request>,
    val userAgent: String? = null,
)

/**
 * Host-provided desktop implementation of [WebViewResolver]. Installed once at sidecar startup
 * via [WebViewResolver.installBackend] (`compareAndSet`), so plugins cannot replace it.
 */
fun interface PageResolveBackend {
    suspend fun resolve(
        spec: PageResolveSpec,
        requestCallBack: (Request) -> Boolean,
    ): PageResolveOutcome
}

/**
 * When used as Interceptor additionalUrls cannot be returned, use WebViewResolver(...).resolveUsingWebView(...)
 * @param interceptUrl will stop the WebView when reaching this url.
 * @param additionalUrls this will make resolveUsingWebView also return all other requests matching the list of Regex.
 * @param userAgent if null then will use the default user agent
 * @param useOkhttp kept for API parity; desktop uses the browser's own network stack on both Windows and Linux.
 * @param script pass custom js to execute
 * @param scriptCallback will be called with the result from custom js
 * @param timeout close webview after timeout
 * */
actual class WebViewResolver actual constructor(
    val interceptUrl: Regex,
    val additionalUrls: List<Regex>,
    val userAgent: String?,
    val useOkhttp: Boolean,
    val script: String?,
    val scriptCallback: ((String) -> Unit)?,
    val timeout: Long,
) : Interceptor {

    actual companion object {
        actual val DEFAULT_TIMEOUT = 60_000L
        actual var webViewUserAgent: String? = null
        private const val TAG = "WebViewResolver"
        private val backend = AtomicReference<PageResolveBackend?>(null)

        /** Installs the host resolve backend once; later calls (including from plugins) return false. */
        fun installBackend(candidate: PageResolveBackend): Boolean =
            backend.compareAndSet(null, candidate)

        internal fun currentBackend(): PageResolveBackend? = backend.get()
    }

    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        return runBlocking {
            val fixedRequest = resolveUsingWebView(request).first
            chain.proceed(fixedRequest ?: request)
        }
    }

    actual suspend fun resolveUsingWebView(
        url: String,
        referer: String?,
        method: String,
        requestCallBack: (Request) -> Boolean,
    ): Pair<Request?, List<Request>> =
        resolveUsingWebView(url, referer, emptyMap(), method, requestCallBack)

    actual suspend fun resolveUsingWebView(
        url: String,
        referer: String?,
        headers: Map<String, String>,
        method: String,
        requestCallBack: (Request) -> Boolean,
    ): Pair<Request?, List<Request>> {
        return try {
            resolveUsingWebView(
                requestCreator(method, url, referer = referer, headers = headers),
                requestCallBack,
            )
        } catch (e: java.lang.IllegalArgumentException) {
            logError(e)
            debugException { "ILLEGAL URL IN resolveUsingWebView!" }
            null to emptyList()
        }
    }

    actual suspend fun resolveUsingWebView(
        request: Request,
        requestCallBack: (Request) -> Boolean,
    ): Pair<Request?, List<Request>> {
        val activeBackend = backend.get()
        if (activeBackend == null) {
            Log.w(TAG, "WebViewResolver backend not installed; returning empty result")
            return null to emptyList()
        }
        val spec = PageResolveSpec(
            request = request,
            interceptUrl = interceptUrl,
            additionalUrls = additionalUrls,
            userAgent = userAgent,
            useOkhttp = useOkhttp,
            script = script,
            scriptCallback = scriptCallback,
            timeoutMs = timeout,
        )
        val outcome = activeBackend.resolve(spec, requestCallBack)
        if (!outcome.userAgent.isNullOrBlank()) {
            webViewUserAgent = outcome.userAgent
        }
        return outcome.fixedRequest to outcome.extraRequests
    }
}
