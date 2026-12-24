package sidecar.settingsui

import android.app.Dialog
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.os.DesktopMainThread
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.BeforeEach
import org.junit.jupiter.api.Test
import sidecar.assertMatchesContract
import java.util.Collections
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Web views in a plugin's settings, whose pages another program shows; the tests play that program. */
class PluginPagesTest {
    private val heard = Collections.synchronizedList(mutableListOf<String>())
    private val orders = mutableListOf<Map<String, Any?>>()
    private var opened: OpenSettings? = null
    private lateinit var web: WebView

    @BeforeEach
    fun cookies() {
        CookieManager.desktopCookies = PluginCookies.shared
        PluginCookies.shared.replace(0, emptyList())
    }

    @AfterEach
    fun closeSettings() {
        opened?.close()
        CookieManager.desktopCookies = null
    }

    /** The settings are a window with nothing but a web view of 200 x 160. */
    private fun open(showsPages: Boolean = true, prepare: (WebView) -> Unit): OpenSettings {
        val settings = OpenSettings({ context -> dialogWith(context, prepare) }, showsPages = showsPages)
        opened = settings
        collect(settings.last)
        return settings
    }

    private lateinit var dialog: Dialog

    private fun dialogWith(context: Context, prepare: (WebView) -> Unit) {
        web = WebView(context)
        prepare(web)
        dialog = Dialog(context)
        dialog.setContentView(web, FrameLayout.LayoutParams(200, 160))
        dialog.show()
    }

    private fun collect(update: SettingsUiUpdate) = update.also { orders += it.pages }

    private fun OpenSettings.tell(vararg events: String) =
        collect(send(SettingsUiInput(kind = "pages", events = json.readTree(events.joinToString(",", "[", "]")))))

    private fun kinds() = orders.map { it["kind"] }

    private fun onMain(work: () -> Unit) = DesktopMainThread.call({ work() }, 5_000L)

    private inner class Listener : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            heard += "leaving ${request.url}"
            return request.url.toString().startsWith("https://stop.")
        }

        override fun onPageStarted(view: WebView, url: String, favicon: android.graphics.Bitmap?) {
            heard += "started $url"
        }

        override fun onPageFinished(view: WebView, url: String) {
            heard += "finished $url with ${CookieManager.getInstance().getCookie(url)}"
            view.evaluateJavascript("document.title") { heard += "answer $it" }
        }

        override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
            heard += "error ${error.description}"
        }
    }

    @Test
    fun aPageIsShownWhereItsViewIsAndThePluginHearsOfIt() {
        val settings = open { view ->
            view.settings.javaScriptEnabled = true
            view.webViewClient = Listener()
            view.webChromeClient = object : WebChromeClient() {
                override fun onReceivedTitle(view: WebView, title: String) { heard += "title $title" }
            }
            view.loadUrl("https://site.test/login", mapOf("Referer" to "https://site.test/"))
        }
        assertEquals(PageView(1, x = 86, y = 80, width = 200, height = 160, zoom = 1f), settings.last.pageView)
        assertEquals(listOf<Any?>("load"), kinds())
        settings.tell(
            """{"kind":"started","page":1,"url":"https://site.test/login"}""",
            """{"kind":"title","page":1,"title":"Sign in"}""",
            """{"kind":"history","page":1,"back":true,"forward":false}""",
            """{"kind":"cookies","revision":0,"cookies":[{"name":"session","value":"s","domain":"site.test","path":"/","secure":true,"httpOnly":true}]}""",
            """{"kind":"finished","page":1,"url":"https://site.test/login"}""",
        )
        val asked = orders.last()
        assertEquals("evaluate" to "document.title", asked["kind"] to asked["script"])
        settings.tell("""{"kind":"evaluated","page":1,"call":${asked["call"]},"value":"\"Sign in\""}""")
        val expected = listOf(
            "started https://site.test/login", "title Sign in", "finished https://site.test/login with session=s", "answer \"Sign in\"",
        )
        assertEquals(expected, heard)
        onMain {
            assertEquals("https://site.test/login" to "Sign in", web.url to web.title)
            assertTrue(web.canGoBack() && !web.canGoForward())
        }
    }

    @Test
    fun whatThePluginAsksOfItsPagesReachesTheBrowser() {
        val settings = open { view ->
            view.addJavascriptInterface(Bridge(), "Android")
            view.settings.userAgentString = "Phone"
            view.settings.setSupportMultipleWindows(true)
            CookieManager.getInstance().setCookie("https://site.test/", "seen=1; Path=/; Secure")
            view.loadUrl("https://site.test/login", mapOf("X-From" to "app"))
            view.evaluateJavascript("go()", null)
            view.goBack()
            view.loadDataWithBaseURL("https://site.test/", "<p>own</p>", "text/html", "utf-8", null)
        }
        onMain {
            CookieManager.getInstance().removeAllCookies(null)
            android.webkit.WebStorage.getInstance().deleteAllData()
            web.destroy()
        }
        val last = collect(settings.poll())
        assertNull(last.pageView)
        val all = SettingsUiUpdate(
            sessionId = "ui-1", mode = "views", open = true, pages = orders,
            pageView = PageView(1, x = 100, y = 80, width = 200, height = 160, zoom = 1.5f),
            screenWidth = 400, screenHeight = 320, scale = 1f,
        )
        assertMatchesContract("plugin_page_orders.json", all)
    }

    /** `extension_runtime` writes the same file from its own types. */
    @Test
    fun everythingTheBrowserTellsIsUnderstood() {
        val told = json.readTree(javaClass.getResource("/contract/plugin_page_events.json"))
        val settings = open { view ->
            view.webViewClient = Listener()
            view.addJavascriptInterface(Bridge(), "Android")
            view.loadUrl("https://site.test/login")
        }
        for (event in told) settings.tell(event.toString())
        settings.until { "token (tök, 7)" in heard }
        val expected = setOf(
            "leaving https://site.test/next", "started https://site.test/next", "finished https://site.test/next with session=s",
            "token (tök, 7)", "answer \"Next\"", "error no connection",
        )
        assertEquals(expected, heard.toSet())
        onMain { assertEquals("Next" to "https://site.test/next#in", web.title to web.url) }
    }

    @Suppress("unused")
    private inner class Bridge {
        @JavascriptInterface
        fun onToken(token: String, count: Int) {
            heard += if (DesktopMainThread.isCurrent()) "on the main thread" else "token ($token, $count)"
        }

        @JavascriptInterface
        fun fails(): Unit = error("a mistake of the plugin")

        fun secret() { heard += "secret" }
    }

    @Test
    fun aPageCallsOnlyWhatIsMeantForIt() {
        val settings = open { view ->
            view.addJavascriptInterface(Bridge(), "Android")
            view.loadUrl("https://site.test/")
        }
        val given = orders.first()
        assertEquals("expose" to listOf("fails", "onToken"), given["kind"] to given["methods"])
        fun call(method: String, arguments: String) =
            """{"kind":"called","page":1,"object":"Android","method":"$method","arguments":"$arguments"}"""
        settings.tell(call("secret", "[]"), call("fails", "[]"), call("onToken", "[1]"), call("onToken", """[\"a\", 2]"""))
        settings.until { heard.isNotEmpty() }
        assertEquals(listOf("token (a, 2)"), heard)
    }

    @Test
    fun aMistakeInOneListenerLeavesTheOthersAlone() {
        val settings = open { view ->
            view.webViewClient = object : WebViewClient() {
                override fun onPageStarted(view: WebView, url: String, favicon: android.graphics.Bitmap?): Unit = error("a mistake")
                override fun onPageFinished(view: WebView, url: String) { heard += "finished" }
            }
            view.loadUrl("https://site.test/")
        }
        val last = settings.tell(
            """{"kind":"started","page":1,"url":"https://site.test/"}""",
            """{"kind":"finished","page":1,"url":"https://site.test/"}""",
            """{"kind":"finished","page":7,"url":"https://nobody.test/"}""",
        )
        assertEquals(listOf("finished"), heard)
        assertTrue(last.open)
    }

    @Test
    fun aPluginMayStopAPageFromLeaving() {
        val settings = open { view ->
            view.webViewClient = Listener()
            view.loadUrl("https://site.test/")
        }
        settings.tell("""{"kind":"leaving","page":1,"url":"https://stop.test/"}""")
        assertEquals("act" to "stop", orders.last()["kind"] to orders.last()["action"])
        settings.tell("""{"kind":"leaving","page":1,"url":"https://go.test/"}""")
        assertEquals(1, kinds().count { it == "act" })
    }

    /** Signing out is often the last thing before a window closes. */
    @Test
    fun whatIsAskedForLastIsStillTold() {
        val settings = open { view -> view.loadUrl("https://site.test/") }
        onMain {
            CookieManager.getInstance().setCookie("https://site.test/", "session=; Max-Age=0; Path=/")
            dialog.dismiss()
        }
        val closed = settings.session.close(settings.last.sessionId)
        assertEquals(listOf<Any?>("setCookie"), closed.pages.map { it["kind"] })
    }

    /** The app gives up waiting in the middle of a slow picture; what came with that one is told next. */
    @Test
    fun ordersThatCameWithASlowPictureAreNotLost() {
        val isSlow = AtomicBoolean(false)
        val settings = open { view ->
            view.background = object : ColorDrawable(Color.WHITE) {
                override fun draw(canvas: Canvas) {
                    if (isSlow.getAndSet(false)) Thread.sleep(700)
                    super.draw(canvas)
                }
            }
            view.loadUrl("https://site.test/")
        }
        onMain {
            isSlow.set(true)
            web.invalidate()
            web.loadUrl("https://site.test/one")
        }
        assertEquals("waiting", collect(settings.poll()).mode)
        repeat(4) { collect(settings.poll()) }
        assertEquals(listOf<Any?>("https://site.test/", "https://site.test/one"), orders.map { it["url"] })
    }

    @Test
    fun withoutABrowserThePageIsOfferedToTheViewersOwn() {
        val settings = open { view -> view.loadUrl("https://site.test/login") }
        val last = settings.tell("""{"kind":"failed","page":null,"reason":"there is none"}""")
        assertEquals("https://site.test/login", last.externalUrl)
        assertNull(last.pageView)
        // Later pages, too.
        onMain { web.loadUrl("https://site.test/again") }
        assertEquals("https://site.test/again", settings.poll().externalUrl)
    }

    @Test
    fun anAppWithoutABrowserIsAskedToOpenThePage() {
        val settings = open(showsPages = false) { view -> view.loadUrl("https://site.test/login") }
        assertEquals("https://site.test/login", settings.last.externalUrl)
        assertTrue(orders.isEmpty())
    }

    private companion object {
        val json = jacksonObjectMapper()
    }
}
