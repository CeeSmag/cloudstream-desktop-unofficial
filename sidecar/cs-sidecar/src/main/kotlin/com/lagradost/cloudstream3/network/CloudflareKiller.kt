package com.lagradost.cloudstream3.network

import com.lagradost.nicehttp.getHeaders
import okhttp3.Headers
import okhttp3.Interceptor
import okhttp3.Response
import java.net.URI
import java.net.URISyntaxException

/**
 * Stand-in for CloudStream's `CloudflareKiller`, which solves Cloudflare challenges in a WebView.
 * The sidecar has no WebView, so requests pass through unchanged: sites that sit behind a
 * Cloudflare challenge will answer 403/503 and the plugin reports that as its own failure.
 * Plugins still link and load because the class has the same shape as the real one.
 */
class CloudflareKiller : Interceptor {
    /**
     * Cookies by host, as in the official app. The sidecar never fills it: Cloudflare is solved by
     * `CloudflareSolver` on the HTTP clients themselves, which attaches the clearance to every request.
     */
    val savedCookies: MutableMap<String, Map<String, String>> = mutableMapOf()

    /**
     * The official app's `getCookieHeaders`: the WebView user agent when one is known, plus the cookies
     * kept for the address's host. Plugins (ArabicSiteD) send these with their own requests. An address
     * that cannot be parsed has no host, so it gets the user agent only; this never throws.
     */
    fun getCookieHeaders(url: String): Headers {
        val userAgentHeaders = WebViewResolver.webViewUserAgent?.let { mapOf("user-agent" to it) } ?: emptyMap()
        return getHeaders(userAgentHeaders, null, savedCookies[hostOf(url)] ?: emptyMap())
    }

    private fun hostOf(url: String): String? =
        try {
            URI(url).host
        } catch (_: URISyntaxException) {
            null
        }

    override fun intercept(chain: Interceptor.Chain): Response {
        val response = chain.proceed(chain.request())
        if (response.code in CHALLENGE_CODES && response.header("Server")?.startsWith("cloudflare") == true) {
            sidecar.SidecarLog.warn("Cloudflare challenge on ${chain.request().url.host}: cannot be solved without a browser")
        }
        return response
    }

    companion object {
        private val CHALLENGE_CODES = setOf(403, 503)

        /** Splits a `Cookie` header value into a name-to-value map. */
        fun parseCookieMap(cookie: String): Map<String, String> =
            cookie.split(";").filter { it.contains("=") }.associate {
                val (name, value) = it.trim().split("=", limit = 2)
                name to value
            }
    }
}
