/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/network/RequestsHelper.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Always routes constructed OkHttpClient instances through URLStub.buildSafeOkHttpClient(...)
 *   so SafeInterceptor, GuardedResolver DNS, CloudflareSolver, and fastFallback(false) are enforced.
 * - Never calls ignoreAllSSLErrors() (the ignoreSSL parameter is kept for binary compatibility only)
 *   and does not attach unguarded DoH resolvers that would bypass GuardedResolver.
 */
package com.lagradost.cloudstream3.network

import android.content.Context
import com.lagradost.cloudstream3.USER_AGENT
import com.lagradost.nicehttp.Requests
import com.lagradost.runtime.loader.stubs.URLStub
import okhttp3.Cache
import okhttp3.Headers
import okhttp3.Headers.Companion.toHeaders
import okhttp3.OkHttpClient
import sidecar.CloudflareSetup
import sidecar.SidecarLog
import java.io.File

private const val HTTP_CACHE_MAX_BYTES = 50L * 1024L * 1024L

// Backwards compatible helper matching official CloudStream binary signature.
fun Requests.initClient(context: Context) {
    this.baseClient = buildDefaultClient(context)
}

/**
 * Compatibility signature for official `Requests.initClient(context, ignoreSSL)`.
 * TLS certificate verification is never disabled on desktop.
 */
fun Requests.initClient(context: Context, ignoreSSL: Boolean = false) {
    this.baseClient = buildDefaultClient(context, ignoreSSL)
}

// Backwards compatible helper matching official CloudStream binary signature.
fun buildDefaultClient(context: Context): OkHttpClient {
    return buildDefaultClient(context, false)
}

/**
 * Builds a guarded [OkHttpClient] routed through [URLStub.buildSafeOkHttpClient].
 * [ignoreSSL] is preserved for plugin ABI compatibility only and is intentionally ignored.
 */
fun buildDefaultClient(context: Context, ignoreSSL: Boolean = false): OkHttpClient {
    CloudflareSetup.installTlsProvider()
    if (ignoreSSL) {
        SidecarLog.debug { "RequestsHelper.buildDefaultClient: ignoring ignoreSSL=true to keep TLS verification enabled" }
    }
    val builder = OkHttpClient.Builder()
        .followRedirects(true)
        .followSslRedirects(true)

    val cacheRoot = runCatching { context.cacheDir }.getOrNull()
    if (cacheRoot != null) {
        runCatching {
            val dir = File(cacheRoot, "http_cache")
            dir.mkdirs()
            builder.cache(Cache(directory = dir, maxSize = HTTP_CACHE_MAX_BYTES))
        }
    }

    return URLStub.buildSafeOkHttpClient(builder)
}

private val DEFAULT_HEADERS = mapOf("user-agent" to USER_AGENT)

/**
 * Set headers > Set cookies > Default headers > Default Cookies
 */
fun getHeaders(
    headers: Map<String, String>,
    cookie: Map<String, String>,
): Headers {
    val cookieMap =
        if (cookie.isNotEmpty()) {
            mapOf(
                "Cookie" to cookie.entries.joinToString(" ") {
                    "${it.key}=${it.value};"
                },
            )
        } else {
            emptyMap()
        }
    val tempHeaders = DEFAULT_HEADERS + headers + cookieMap
    return tempHeaders.toHeaders()
}
