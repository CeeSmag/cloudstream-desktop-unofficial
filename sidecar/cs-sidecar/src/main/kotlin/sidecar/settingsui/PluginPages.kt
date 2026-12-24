package sidecar.settingsui

import android.net.Uri
import android.os.DesktopMainThread
import android.webkit.DesktopWebHost
import android.webkit.ValueCallback
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import com.fasterxml.jackson.module.kotlin.readValue
import java.util.concurrent.ConcurrentLinkedQueue

/** Where on the screen a page is seen, in its pixels, and how much larger than usual. */
data class PageView(val page: Int, val x: Int, val y: Int, val width: Int, val height: Int, val zoom: Float)

/**
 * The web views of an open settings screen, as far as the browser that shows their pages is
 * concerned: what plugins ask of a view becomes a command for it (`core_model::PageCommand`), and
 * what it tells (`core_model::PageEvent`) is passed to the view's listeners.
 *
 * Views belong to the main thread; what comes from another one is done there.
 */
internal class PluginPages(
    private val cookies: PluginCookies = PluginCookies.shared,
    /** There is no browser after all: the addresses that views wanted to show. */
    private val onMissing: (List<String>) -> Unit,
) : DesktopWebHost {
    private class Page(val id: Int, val view: WebView) {
        val exposed = HashMap<String, List<String>>()
        val answers = HashMap<Long, ValueCallback<String>>()
        var hadRoom = false
    }

    private val pages = LinkedHashMap<WebView, Page>()
    private val commands = ConcurrentLinkedQueue<Map<String, Any?>>()
    private val calls = PageCalls()
    private var lastPage = 0
    private var lastCall = 0L
    private var closed = false

    fun open() {
        cookies.tellTo { change ->
            commands += when (change) {
                is CookieChange.Set -> mapOf("kind" to "setCookie", "revision" to change.revision, "cookie" to change.cookie)
                is CookieChange.Clear -> mapOf("kind" to "clearCookies", "revision" to change.revision)
            }
        }
        WebView.desktopHost = this
    }

    fun close() {
        if (closed) return
        closed = true
        if (WebView.desktopHost === this) WebView.desktopHost = null
        cookies.tellTo(null)
        calls.close()
        pages.clear()
    }

    /** What the browser is to do, in order. */
    fun takeCommands(): List<Map<String, Any?>> = buildList {
        while (size < MOST_COMMANDS) add(commands.poll() ?: break)
    }

    /** The page on the topmost window; of several the one that was opened last. */
    fun view(trees: PlacedTrees, window: Long, size: ScreenSize): PageView? {
        val least = SMALLEST_SIDE_DP * size.density
        return pages.values.reversed().firstNotNullOfOrNull { page ->
            val seen = trees.seen(page.view, window)?.takeIf { it.width() >= least && it.height() >= least }
            seen?.let {
                page.hadRoom = true
                PageView(page.id, it.left, it.top, it.width(), it.height(), size.density / size.scale)
            }
        }
    }

    override fun load(view: WebView, url: String, headers: Map<String, String>) = onPage(view) { page ->
        send(page, "load", "url" to url, "headers" to headers.map { listOf(it.key, it.value) }, *settingsOf(view))
    }

    override fun showHtml(view: WebView, baseUrl: String?, html: String) = onPage(view) { page ->
        send(page, "showHtml", "baseUrl" to baseUrl, "html" to html, *settingsOf(view))
    }

    override fun evaluate(view: WebView, script: String?, callback: ValueCallback<String>?) = DesktopMainThread.runOrPost {
        val page = pages[view]
        if (page == null || script == null) {
            callback?.let { later { it.onReceiveValue("null") } }
        } else {
            lastCall++
            if (callback != null) page.answers[lastCall] = callback
            send(page, "evaluate", "call" to if (callback != null) lastCall else 0L, "script" to script)
        }
    }

    override fun act(view: WebView, action: String) = DesktopMainThread.runOrPost {
        pages[view]?.let { page ->
            if (action == "reload") expose(page)
            send(page, "act", "action" to action)
        }
    }

    override fun destroy(view: WebView) = DesktopMainThread.runOrPost { pages[view]?.let(::end) }

    override fun clearStorage() {
        commands += mapOf("kind" to "clearStorage")
    }

    private fun onPage(view: WebView, work: (Page) -> Unit) = DesktopMainThread.runOrPost {
        if (closed) return@runOrPost
        view.setDesktopNote(null)
        val page = pages[view] ?: begin(view)
        expose(page)
        work(page)
    }

    private fun begin(view: WebView): Page {
        // Plugins often forget to destroy a view whose window is closed; on Android it is collected.
        if (pages.size >= MOST_PAGES) {
            val unused = pages.values.firstOrNull { it.hadRoom && !it.view.isAttachedToWindow } ?: pages.values.first()
            end(unused)
        }
        lastPage++
        return Page(lastPage, view).also { pages[view] = it }
    }

    private fun end(page: Page) {
        pages.remove(page.view)
        commands += mapOf("kind" to "close", "page" to page.id)
    }

    /** Objects that were added since are there from the next page on, as on Android. */
    private fun expose(page: Page) {
        for ((name, target) in page.view.desktopInterfaces) {
            val methods = PageCalls.methodsOf(target).map { it.name }.distinct().sorted()
            if (page.exposed.put(name, methods) != methods) {
                send(page, "expose", "object" to name, "methods" to methods)
            }
        }
    }

    private fun settingsOf(view: WebView): Array<Pair<String, Any?>> = arrayOf(
        "userAgent" to view.settings.chosenUserAgent,
        "opensWindows" to view.settings.supportMultipleWindows,
    )

    private fun send(page: Page, kind: String, vararg details: Pair<String, Any?>) {
        commands += mapOf("kind" to kind, "page" to page.id, *details)
    }

    /** What happened in the browser. A mistake of the plugin in one listener leaves the others alone. */
    fun apply(events: JsonNode) {
        for (event in events) {
            try {
                apply(event["kind"]?.asText().orEmpty(), event)
            } catch (mistake: Exception) {
                DesktopMainThread.log(mistake)
            } catch (mistake: LinkageError) {
                DesktopMainThread.log(mistake)
            }
        }
    }

    private fun apply(kind: String, event: JsonNode) {
        if (closed) return
        val page = event["page"]?.takeIf { it.isInt }?.let { id -> pages.values.firstOrNull { it.id == id.asInt() } }
        when (kind) {
            "ready" -> event.text("userAgent").takeIf(String::isNotBlank)?.let(WebSettings::setDesktopUserAgent)
            "cookies" -> cookies.replace(event["revision"].asLong(), json.readValue(event["cookies"].traverse(json)))
            "failed" -> if (event["page"]?.isInt == true) page?.let { failed(it, event.text("reason")) } else missing()
            else -> if (page != null) applyTo(page, kind, event)
        }
    }

    private fun applyTo(page: Page, kind: String, event: JsonNode) {
        val view = page.view
        val client = view.webViewClient
        val chrome = view.webChromeClient
        when (kind) {
            "leaving" -> leaving(page, client, event.text("url"))
            "started" -> {
                view.setDesktopUrl(event.text("url"))
                client?.onPageStarted(view, event.text("url"), null)
                client?.doUpdateVisitedHistory(view, event.text("url"), false)
            }
            "moved" -> {
                view.setDesktopUrl(event.text("url"))
                client?.doUpdateVisitedHistory(view, event.text("url"), false)
            }
            "history" -> view.setDesktopHistory(event["back"].asBoolean(), event["forward"].asBoolean())
            "progress" -> {
                view.setDesktopProgress(event["percent"].asInt())
                chrome?.onProgressChanged(view, event["percent"].asInt())
            }
            "title" -> {
                view.setDesktopTitle(event.text("title"))
                chrome?.onReceivedTitle(view, event.text("title"))
            }
            "finished" -> {
                client?.onPageCommitVisible(view, event.text("url"))
                client?.onPageFinished(view, event.text("url"))
            }
            "evaluated" -> page.answers.remove(event["call"].asLong())?.onReceiveValue(event.text("value"))
            "called" -> view.desktopInterfaces[event.text("object")]?.let { target ->
                calls.call(target, event.text("method"), json.readTree(event.text("arguments")).toList())
            }
        }
    }

    /** The page goes somewhere else on its own; the plugin may want to go there itself instead. */
    private fun leaving(page: Page, client: WebViewClient?, url: String) {
        if (client?.shouldOverrideUrlLoading(page.view, PageRequest(url)) == true) {
            send(page, "act", "action" to "stop")
        }
    }

    private fun failed(page: Page, reason: String) {
        val view = page.view
        view.setDesktopNote(reason)
        val error = object : WebResourceError() {
            override fun getErrorCode() = WebViewClient.ERROR_CONNECT
            override fun getDescription() = reason
        }
        view.webViewClient?.onReceivedError(view, PageRequest(view.url.orEmpty()), error)
    }

    private fun missing() {
        val wanted = pages.keys.mapNotNull { it.url }
        pages.keys.forEach { it.setDesktopNote("CloudStream cannot show web pages on this computer") }
        close()
        onMissing(wanted)
    }

    private fun later(work: () -> Unit) {
        DesktopMainThread.post(work)
    }

    private class PageRequest(private val address: String) : WebResourceRequest {
        override fun getUrl(): Uri = Uri.parse(address)
        override fun isForMainFrame() = true
        override fun isRedirect() = false
        override fun hasGesture() = false
        override fun getMethod() = "GET"
        override fun getRequestHeaders(): Map<String, String> = emptyMap()
    }

    private companion object {
        /** Web views a plugin has open at a time; more are of windows it closed. */
        const val MOST_PAGES = 5
        const val MOST_COMMANDS = 200

        /** Smaller ones are hidden helpers. */
        const val SMALLEST_SIDE_DP = 40f
        val json = jacksonObjectMapper()

        fun JsonNode.text(name: String): String = this[name]?.asText().orEmpty()
    }
}
