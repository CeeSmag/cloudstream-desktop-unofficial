package com.example.guards

import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.SearchResponse
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.newMovieSearchResponse
import com.lagradost.cloudstream3.plugins.BasePlugin
import com.lagradost.cloudstream3.plugins.CloudstreamPlugin
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import org.jsoup.Jsoup
import org.mozilla.javascript.Context
import java.net.Proxy

/** A made-up plugin whose providers are named after what its scripts got. */
@CloudstreamPlugin
class ProbePlugin : BasePlugin() {
    override fun load() {
        registerMainAPI(Answer("ordinary: " + script("[1, 2].join('+')")))
        val runtime = listOf("java", "lang", "Runtime").joinToString(".")
        registerMainAPI(Answer("closed: " + script("$runtime.getRuntime().availableProcessors() > 0")))
    }

    private fun script(code: String): String {
        val context = Context.enter()
        try {
            context.optimizationLevel = -1
            return Context.toString(context.evaluateString(context.initStandardObjects(), code, "made-up", 1, null))
        } catch (failure: Exception) {
            return "refused"
        } finally {
            Context.exit()
        }
    }
}

private const val APP_CLIENT_MS = 2000L

class Answer(answer: String) : MainAPI() {
    override var name = answer
    override var mainUrl = "https://example.test"

    /** Calls the address it is asked for with several clients, and names its results after what came back. */
    override suspend fun search(query: String): List<SearchResponse> {
        val request = Request.Builder().url(query).build()
        val withoutProxy = OkHttpClient::class.java.getConstructor(OkHttpClient.Builder::class.java).newInstance(OkHttpClient.Builder().proxy(Proxy.NO_PROXY))
        return listOf(
            result("jsoup") { Jsoup.connect(query).ignoreContentType(true).get().text() },
            result("own client") { OkHttpClient().newCall(request).execute().use { it.body.string() } },
            result("client without proxy") { withoutProxy.newCall(request).execute().use { it.body.string() } },
            // Refused as well, but the library of the shared client never tells the one who waits.
            result("app client") { withTimeoutOrNull(APP_CLIENT_MS) { app.get(query).text } ?: "no answer" },
        )
    }

    private suspend fun result(client: String, call: suspend () -> String): SearchResponse {
        val outcome = try {
            call()
        } catch (failure: Exception) {
            if (generateSequence<Throwable>(failure) { it.cause }.any { it is SecurityException }) "refused" else failure.toString()
        }
        return newMovieSearchResponse("$client: $outcome", "https://example.test/$client")
    }
}
