/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/network/CloudflareKiller.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Cloudflare challenges are solved at the HTTP-client layer by CloudflareSolver instead of an
 *   in-process Android WebView / CookieManager.
 * - savedCookies uses ConcurrentHashMap for safe access across OkHttp dispatcher threads.
 */
package com.lagradost.cloudstream3.network

import com.lagradost.nicehttp.getHeaders
import com.lagradost.runtime.loader.stubs.CloudflareSolver
import okhttp3.Headers
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.Response
import java.net.URI
import java.net.URISyntaxException
import java.util.concurrent.ConcurrentHashMap

/**
 * Compatibility implementation of CloudStream's `CloudflareKiller`.
 *
 * Cloudflare challenges are solved at the HTTP-client layer by [CloudflareSolver]; this class keeps
 * plugins that instantiate `CloudflareKiller` working and exposes the live clearance cookies and
 * browser user agent for their exact origin through [getCookieHeaders] and [savedCookies].
 */
class CloudflareKiller : Interceptor {
    /**
     * Cookies by host, as in the official app. Populated with live [CloudflareSolver] clearances
     * when requests pass through [intercept], and still writable by plugins directly.
     */
    val savedCookies: MutableMap<String, Map<String, String>> = ConcurrentHashMap()

    /**
     * The official app's `getCookieHeaders`: the verified browser user agent when one is known, plus
     * cookies kept for the address's origin/host. Live [CloudflareSolver] clearances are scoped by
     * exact origin (scheme, host, port) and expiry; explicit entries in [savedCookies] take precedence.
     */
    fun getCookieHeaders(url: String): Headers {
        val clearance = url.toHttpUrlOrNull()
            ?.let { CloudflareSolver.clearanceFor(it) }
            ?.takeIf { !it.browserOnly }
        val agent = clearance?.userAgent ?: WebViewResolver.webViewUserAgent
        val userAgentHeaders = agent?.let { mapOf("user-agent" to it) } ?: emptyMap()
        val cookies = buildMap {
            clearance?.cookies?.let(::putAll)
            hostOf(url)?.let { savedCookies[it] }?.let(::putAll)
        }
        return getHeaders(userAgentHeaders, null, cookies)
    }

    private fun hostOf(url: String): String? =
        try {
            URI(url).host
        } catch (_: URISyntaxException) {
            null
        }

    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        val response = chain.proceed(request)
        val live = CloudflareSolver.clearanceFor(request.url)?.takeIf { !it.browserOnly && it.cookies.isNotEmpty() }
        if (live != null) {
            savedCookies[request.url.host] = live.cookies
        } else if (CloudflareSolver.exchangeDir == null &&
            response.code in CHALLENGE_CODES &&
            response.header("Server")?.startsWith("cloudflare") == true
        ) {
            // The site that answers, which a redirect can make another one than the site that was asked.
            sidecar.SidecarLog.warn("Cloudflare challenge on ${response.request.url.host}: cannot be solved without a browser")
        }
        return response
    }

    companion object {
        const val TAG = "CloudflareKiller"


        private val CHALLENGE_CODES = setOf(403, 503)

        /** Splits a `Cookie` header value into a name-to-value map. */
        fun parseCookieMap(cookie: String): Map<String, String> =
            cookie.split(";").filter { it.contains("=") }.associate {
                val (name, value) = it.trim().split("=", limit = 2)
                name to value
            }
    }
}
