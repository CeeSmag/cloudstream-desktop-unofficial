package com.lagradost.runtime.loader.stubs

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Request
import okhttp3.Response

/**
 * How [CloudflareSolver] rewrites a plugin's request on its way through Cloudflare's checks: which site a check
 * belongs to, what goes along to another site, and what the browser window opens. Pure.
 */
object CloudflareSolverRequests {
    /** The owner of a clearance: what Cloudflare's cookie and the browser window are valid for. */
    internal data class Origin(val scheme: String, val host: String, val port: Int)

    internal fun originOf(url: HttpUrl) = Origin(url.scheme, url.host, url.port)

    /** What a plugin sets for the one site it asks, and no other site may get. */
    private val CREDENTIALS = listOf("Authorization", "Cookie", "Proxy-Authorization", "Host")

    private val PRESERVE_METHOD_REDIRECTS = setOf(307, 308)

    private fun Request.Builder.withoutCredentials(): Request.Builder = apply { CREDENTIALS.forEach(::removeHeader) }

    /**
     * The request that [response] answers, ready to be sent once more. OkHttp follows redirects by itself, so the site
     * that answers can be another one than [sent] was for; OkHttp takes everything but `Authorization` along to it.
     */
    internal fun answeredRequest(sent: Request, response: Response): Request {
        val reached = response.request
        if (originOf(reached.url) == originOf(sent.url)) return reached
        return reached.newBuilder().withoutCredentials().build()
    }

    /** Rewrites [from] for [location] under HTTP redirect rules, never carrying sensitive headers across origins. */
    fun redirectRequest(from: Request, location: HttpUrl, status: Int): Request {
        val builder = from.newBuilder().url(location)
        if (originOf(location) != originOf(from.url)) builder.withoutCredentials()
        if (status !in PRESERVE_METHOD_REDIRECTS && from.method != "GET" && from.method != "HEAD") {
            builder.method("GET", null)
                .removeHeader("Transfer-Encoding")
                .removeHeader("Content-Length")
                .removeHeader("Content-Type")
        }
        return builder.build()
    }

    /**
     * Picks the safe browser-GET URL to verify [challenged]'s origin. GET requests open their own URL;
     * non-GET requests (such as search/AJAX POSTs) verify via a same-origin Referer or the origin root
     * so the browser never navigates a state-changing request directly.
     */
    internal fun verificationTarget(challenged: Request): Pair<HttpUrl, Boolean> {
        if (challenged.method == "GET") {
            return challenged.url.newBuilder().fragment(null).build() to false
        }
        val origin = originOf(challenged.url)
        val sameOriginReferer = challenged.header("Referer")
            ?.toHttpUrlOrNull()
            ?.takeIf {
                (it.scheme == "http" || it.scheme == "https") &&
                    originOf(it) == origin &&
                    it.username.isEmpty() &&
                    it.password.isEmpty()
            }
            ?.newBuilder()?.fragment(null)?.build()
        val probe = sameOriginReferer ?: challenged.url.newBuilder().encodedPath("/").query(null).fragment(null).build()
        return probe to true
    }
}
