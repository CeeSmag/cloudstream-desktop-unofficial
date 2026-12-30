package sidecar

import android.content.Context
import com.lagradost.cloudstream3.USER_AGENT
import com.lagradost.cloudstream3.network.buildDefaultClient
import com.lagradost.cloudstream3.network.getHeaders
import com.lagradost.cloudstream3.network.initClient
import com.lagradost.nicehttp.Requests
import com.lagradost.runtime.loader.stubs.CloudflareSolver
import okhttp3.Request
import java.io.IOException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class RequestsHelperTest {
    @Test
    fun `getHeaders merges default UA, custom headers, and cookies in precedence order`() {
        val defaultsOnly = getHeaders(emptyMap(), emptyMap())
        assertEquals(USER_AGENT, defaultsOnly["user-agent"])

        val overridden = getHeaders(
            headers = mapOf("user-agent" to "CustomUA/1.0", "X-Test" to "1"),
            cookie = mapOf("a" to "1", "b" to "2"),
        )
        assertEquals("CustomUA/1.0", overridden["user-agent"])
        assertEquals("1", overridden["X-Test"])
        val cookie = overridden["Cookie"].orEmpty()
        assertTrue(cookie.contains("a=1;") && cookie.contains("b=2;"), "got $cookie")
    }

    @Test
    fun `buildDefaultClient and initClient enforce URLStub guards and never disable TLS verification`() {
        val ctx = Context()
        val standard = buildDefaultClient(ctx)
        val ignoreSslRequested = buildDefaultClient(ctx, ignoreSSL = true)

        for (client in listOf(standard, ignoreSslRequested)) {
            assertFalse(client.fastFallback, "fastFallback must stay disabled for AppContainer safety")
            assertTrue(
                client.interceptors.contains(CloudflareSolver.interceptor),
                "CloudflareSolver interceptor must be installed",
            )
            assertTrue(
                client.networkInterceptors.contains(CloudflareSolver.clearanceScope),
                "CloudflareSolver clearanceScope network interceptor must be installed",
            )
            assertRefused("loopback must be blocked by URLStub SafeInterceptor") {
                client.newCall(Request.Builder().url("http://127.0.0.1:8080/secret").build()).execute().close()
            }
            assertRefused("private RFC1918 host must be blocked") {
                client.newCall(Request.Builder().url("http://10.0.0.1/internal").build()).execute().close()
            }
            // Verify hostnameVerifier is the strict default verifier, NOT an all-trusting bypass.
            assertFalse(
                client.hostnameVerifier.verify("wrong.example.test", javax.net.ssl.SSLContext.getDefault().createSSLEngine().session),
                "hostnameVerifier must NOT blindly return true even when ignoreSSL=true",
            )
        }

        val req = Requests()
        req.initClient(ctx)
        assertFalse(req.baseClient.fastFallback)
        assertRefused("shared client") {
            req.baseClient.newCall(Request.Builder().url("http://localhost/x").build()).execute().close()
        }

        val req2 = Requests()
        req2.initClient(ctx, ignoreSSL = true)
        assertFalse(req2.baseClient.fastFallback)
        assertRefused("shared client") {
            req2.baseClient.newCall(Request.Builder().url("http://127.0.0.1/x").build()).execute().close()
        }
    }

    /** As an `IOException`: whoever waits for a call hears of no other kind. */
    private fun assertRefused(why: String, call: () -> Unit) =
        assertTrue(assertFailsWith<IOException>(why, call).message.orEmpty().endsWith("is blocked!"), why)
}
