package sidecar

import com.lagradost.cloudstream3.network.CloudflareKiller
import com.lagradost.cloudstream3.network.WebViewResolver
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** getCookieHeaders as the official app has it: the WebView user agent plus the cookies kept for the host. */
class CloudflareKillerTest {
    @AfterTest
    fun forgetUserAgent() {
        WebViewResolver.webViewUserAgent = null
    }

    @Test
    fun `getCookieHeaders without cookies or agent gives no headers`() {
        assertEquals(0, CloudflareKiller().getCookieHeaders("https://site.test/page").size)
    }

    @Test
    fun `getCookieHeaders sends the host's saved cookies to that host only`() {
        val killer = CloudflareKiller()
        killer.savedCookies["site.test"] = mapOf("cf_clearance" to "abc", "session" to "1")
        val cookie = killer.getCookieHeaders("https://site.test/watch?id=2")["cookie"]
        assertTrue(cookie != null && "cf_clearance=abc" in cookie && "session=1" in cookie, "got $cookie")
        assertNull(killer.getCookieHeaders("https://other.test/")["cookie"])
    }

    @Test
    fun `getCookieHeaders carries the WebView user agent when one is known`() {
        WebViewResolver.webViewUserAgent = "Mozilla/5.0 Test"
        assertEquals("Mozilla/5.0 Test", CloudflareKiller().getCookieHeaders("https://site.test/")["user-agent"])
    }

    @Test
    fun `getCookieHeaders with an address that cannot be parsed gives the agent only and never throws`() {
        WebViewResolver.webViewUserAgent = "Mozilla/5.0 Test"
        val headers = CloudflareKiller().getCookieHeaders("ht tp://not a url")
        assertEquals("Mozilla/5.0 Test", headers["user-agent"])
        assertNull(headers["cookie"])
    }
}
