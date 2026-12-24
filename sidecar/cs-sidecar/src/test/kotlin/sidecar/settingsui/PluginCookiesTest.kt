package sidecar.settingsui

import org.junit.jupiter.api.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class PluginCookiesTest {
    private val cookies = PluginCookies(now = { NOW })
    private val told = mutableListOf<CookieChange>()

    private fun cookie(name: String, value: String = "1", domain: String = "site.test", expires: Double? = null) =
        PageCookie(name, value, domain, path = "/", expires = expires)

    @Test
    fun aCookieGoesWhereTheSiteWantsIt() {
        assertTrue(cookies.set("https://www.site.test/account/in", "own=1"))
        assertTrue(cookies.set("https://www.site.test/account/in", "all=2; Domain=site.test; Path=/"))
        assertTrue(cookies.set("https://www.site.test/", "safe=3; Secure; Path=/"))
        // The path of the page is the longer one, and longer ones come first.
        assertEquals("own=1; all=2; safe=3", cookies.get("https://www.site.test/account/x"))
        assertEquals("all=2", cookies.get("http://site.test/"))
        assertEquals("all=2", cookies.get("http://other.site.test"))
        assertEquals("all=2", cookies.get("www.site.test"), "an address without http is one with it")
        assertEquals("all=2; safe=3", cookies.get("https://www.site.test/accounts"))
        assertNull(cookies.get("https://evilsite.test/"))
        assertNull(cookies.get("not an address"))
    }

    @Test
    fun aSiteCannotSetCookiesOfAnother() {
        assertFalse(cookies.set("https://site.test/", "a=1; Domain=other.test"))
        assertFalse(cookies.set("https://site.test/", "a=1; Domain=test"))
        assertFalse(cookies.set("https://site.test/", "nothing"))
        assertFalse(cookies.any())
    }

    @Test
    fun aCookieEndsWhenItsTimeIsOver() {
        cookies.replace(0, listOf(cookie("old", expires = NOW - 1), cookie("new", expires = NOW + 1), cookie("visit")))
        assertEquals("new=1; visit=1", cookies.get("https://site.test/"))
        // The usual way to sign out.
        cookies.set("https://site.test/", "new=; Max-Age=0; Path=/")
        assertEquals("visit=1", cookies.get("https://site.test/"))
    }

    @Test
    fun theBrowserHearsOfEveryChange() {
        cookies.set("https://site.test/", "before=1; Path=/")
        cookies.tellTo(told::add)
        cookies.replace(0, listOf(cookie("visit"), cookie("lasting", expires = NOW + 9)))
        cookies.set("https://site.test/", "mine=2; Path=/")
        assertTrue(cookies.remove(sessionOnly = true))
        assertEquals("lasting=1", cookies.get("https://site.test/"))
        assertTrue(cookies.remove(sessionOnly = false))
        assertFalse(cookies.remove(sessionOnly = false))
        val expected = listOf(
            CookieChange.Set(1, cookie("mine", "2")),
            CookieChange.Set(2, cookie("visit", expires = 0.0)),
            CookieChange.Set(3, cookie("mine", "2", expires = 0.0)),
            CookieChange.Clear(4),
            // The browser may have some that were not told yet.
            CookieChange.Clear(5),
        )
        assertEquals(expected, told)
        cookies.tellTo(null)
        cookies.set("https://site.test/", "after=1")
        assertEquals(5, told.size)
    }

    @Test
    fun whatTheBrowserHadBeforeAChangeDoesNotUndoIt() {
        cookies.tellTo(told::add)
        cookies.set("https://site.test/", "mine=1; Path=/")
        cookies.replace(0, listOf(cookie("other")))
        assertEquals("mine=1", cookies.get("https://site.test/"))
        cookies.replace(1, listOf(cookie("other"), cookie("mine")))
        assertEquals("other=1; mine=1", cookies.get("https://site.test/"))
    }

    /**
     * Several threads of the plugin change cookies while the browser, on a thread of its own, takes
     * the changes over and tells what it has. A plugin always finds its own last change, and in the
     * end both have the same.
     */
    @Test
    fun raceTheBrowsersCookiesNeverUndoAChangeOfThePlugin() {
        val changes = LinkedBlockingQueue<CookieChange>()
        cookies.tellTo(changes::add)
        val browser = LinkedHashMap<String, PageCookie>()
        val wanted = THREADS * ROUNDS
        val browsing = thread(isDaemon = true) {
            repeat(wanted) {
                val change = changes.poll(10, TimeUnit.SECONDS) as? CookieChange.Set ?: return@thread
                browser[change.cookie.name] = change.cookie
                cookies.replace(change.revision, browser.values.toList())
            }
        }
        val start = CountDownLatch(1)
        val undone = java.util.concurrent.atomic.AtomicInteger()
        val plugin = List(THREADS) { number ->
            thread(isDaemon = true) {
                start.await()
                repeat(ROUNDS) { round ->
                    cookies.set("https://site.test/", "c$number=$round; Path=/")
                    val own = cookies.get("https://site.test/").orEmpty().split("; ")
                    if ("c$number=$round" !in own) undone.incrementAndGet()
                }
            }
        }
        start.countDown()
        plugin.forEach { it.join(20_000) }
        browsing.join(20_000)
        assertEquals(0, undone.get(), "changes that were undone")
        val end = List(THREADS) { "c$it=${ROUNDS - 1}" }.toSet()
        assertEquals(end, cookies.get("https://site.test/").orEmpty().split("; ").toSet())
        assertEquals(end, browser.values.map { "${it.name}=${it.value}" }.toSet())
    }

    private companion object {
        const val NOW = 1_000_000.0
        const val THREADS = 4
        const val ROUNDS = 500
    }
}
