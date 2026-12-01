/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/network/DdosGuardKiller.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Replaced unguarded Requests().get(...) with the guarded shared `app` client and added
 *   explicit URLStub scheme/host validation + bypass-path sanitization to prevent SSRF.
 * - Closed the 403 response before retrying to avoid connection/socket leaks.
 * - Uses ConcurrentHashMap for savedCookiesMap and @Volatile for ddosBypassPath for thread safety.
 */
package com.lagradost.cloudstream3.network

import com.lagradost.cloudstream3.app
import com.lagradost.nicehttp.cookies
import com.lagradost.runtime.loader.stubs.URLStub
import kotlinx.coroutines.runBlocking
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.Request
import okhttp3.Response
import java.util.concurrent.ConcurrentHashMap

/**
 * @param alwaysBypass will pre-emptively fetch ddos guard cookies if true.
 * If false it will only try to get cookies when a request returns 403
 */
// As seen in https://github.com/anime-dl/anime-downloader/blob/master/anime_downloader/sites/erairaws.py
class DdosGuardKiller(private val alwaysBypass: Boolean) : Interceptor {
    val savedCookiesMap: MutableMap<String, Map<String, String>> = ConcurrentHashMap()

    @Volatile
    private var ddosBypassPath: String? = null

    override fun intercept(chain: Interceptor.Chain): Response = runBlocking {
        val request = chain.request()
        if (alwaysBypass) return@runBlocking bypassDdosGuard(request)

        val response = chain.proceed(request)
        return@runBlocking if (response.code == 403) {
            response.close()
            bypassDdosGuard(request)
        } else {
            response
        }
    }

    private suspend fun bypassDdosGuard(request: Request): Response {
        URLStub.validateScheme(request.url.scheme)
        URLStub.validateHost(request.url.host)

        val existing = savedCookiesMap[request.url.host]
        val cookies = existing ?: run {
            val path = ddosBypassPath ?: Regex("'(.*?)'").find(
                app.get(CHECK_JS_URL).text,
            )?.groupValues?.getOrNull(1)?.also { ddosBypassPath = it }

            val safePath = path?.takeIf { it.startsWith("/") && !it.startsWith("//") } ?: ""
            val bypassUrl = request.url.scheme + "://" + request.url.host + safePath
            val parsedBypass = bypassUrl.toHttpUrlOrNull()
                ?: throw SecurityException("Plugin Security: invalid DDoS-Guard bypass URL")
            URLStub.validateScheme(parsedBypass.scheme)
            URLStub.validateHost(parsedBypass.host)

            app.get(bypassUrl).cookies.also { fetched ->
                savedCookiesMap[request.url.host] = fetched
            }
        }

        val headers = getHeaders(request.headers.toMap(), cookies + request.cookies)
        return app.baseClient.newCall(
            request.newBuilder()
                .headers(headers)
                .build(),
        ).execute()
    }

    companion object {
        private const val CHECK_JS_URL = "https://check.ddos-guard.net/check.js"

        @JvmField
        val `$stable`: Int = 0
    }
}
