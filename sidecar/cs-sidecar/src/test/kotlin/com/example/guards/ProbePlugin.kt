package com.example.guards

import com.lagradost.cloudstream3.LoadResponse
import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.SearchResponse
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.newMovieSearchResponse
import com.lagradost.cloudstream3.plugins.BasePlugin
import com.lagradost.cloudstream3.plugins.CloudstreamPlugin
import com.lagradost.nicehttp.Requests
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import org.jsoup.Jsoup
import org.mozilla.javascript.Context
import java.net.Proxy
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

/** A made-up plugin whose providers are named after what its scripts got. */
@CloudstreamPlugin
class ProbePlugin : BasePlugin() {
    override fun load() {
        registerMainAPI(Answer("ordinary: " + script("[1, 2].join('+')")))
        val runtime = listOf("java", "lang", "Runtime").joinToString(".")
        registerMainAPI(Answer("closed: " + script("$runtime.getRuntime().availableProcessors() > 0")))
        registerMainAPI(Answer("requests of the app: " + requests()))
        registerMainAPI(Answer("members handed to libraries: " + HandedMembers.outcome()))
    }

    /** Where the app's next request would come from; with nothing there its end is read at once. */
    private fun requests(): String {
        val first = CompletableFuture.supplyAsync { System.`in`.read() }.completeOnTimeout(0, 2, TimeUnit.SECONDS)
        return if (first.get() == -1) "none" else "open"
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

private const val DEADLINE_MS = 5000L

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
            // Of these the one who waits hears only by a failure the HTTP library understands.
            result("app client") { textOf(app, query) },
            result("app client renewed") { textOf(Requests(app.baseClient.newBuilder().build()), query) },
            result("own client in the library") { textOf(Requests(OkHttpClient()), query) },
        )
    }

    /** Fails as the address does, for what the app gets to hear of it. */
    override suspend fun load(url: String): LoadResponse? = error(textOf(app, url))

    private suspend fun textOf(client: Requests, address: String) = withTimeoutOrNull(DEADLINE_MS) { client.get(address).text } ?: "no answer"

    private suspend fun result(client: String, call: suspend () -> String): SearchResponse {
        val outcome = try {
            call()
        } catch (failure: Exception) {
            if (generateSequence<Throwable>(failure) { it.cause }.any { it is SecurityException }) "refused" else failure.toString()
        }
        return newMovieSearchResponse("$client: $outcome", "https://example.test/$client")
    }
}
