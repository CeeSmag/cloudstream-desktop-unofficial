package sidecar

import com.lagradost.cloudstream3.network.CloudflareKiller
import com.lagradost.cloudstream3.network.WebViewResolver
import com.lagradost.runtime.loader.stubs.CloudflareSolver
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import java.io.File
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** getCookieHeaders as the official app has it: the WebView user agent plus the cookies kept for the host. */
class CloudflareKillerTest {
    @AfterTest
    fun forgetState() {
        CloudflareSolver.reset()
        CloudflareSolver.exchangeDir = null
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

    private fun writeAtomically(dir: File, name: String, text: String) {
        val tmp = File(dir, "$name.tmp")
        tmp.writeText(text)
        tmp.renameTo(File(dir, name))
    }

    @Test
    fun `getCookieHeaders and savedCookies reflect live CloudflareSolver clearance scoped to exact origin and expiry`() {
        val dir = Files.createTempDirectory("cs-cfkiller-").toFile()
        var now = 1_000_000L
        CloudflareSolver.exchangeDir = dir
        CloudflareSolver.clock = { now }
        val answered = mutableSetOf<String>()
        val responder = thread(isDaemon = true) {
            while (!Thread.currentThread().isInterrupted) {
                val req = dir.listFiles()?.firstOrNull { it.name.startsWith("request-") && it.name.endsWith(".txt") }
                if (req != null && answered.add(req.name)) {
                    val id = req.name.removePrefix("request-").removeSuffix(".txt")
                    writeAtomically(
                        dir,
                        "result-$id.txt",
                        "ok=true\nuserAgent=EdgeWV/130\nvalidUntil=${now + 60_000L}\ncookie=cf_clearance=fresh\ncookie=sid=9\n",
                    )
                }
                try {
                    Thread.sleep(20)
                } catch (_: InterruptedException) {
                    break
                }
            }
        }
        try {
            val killer = CloudflareKiller()
            val client = OkHttpClient.Builder()
                .addInterceptor(CloudflareSolver.interceptor)
                .addInterceptor(killer)
                .addInterceptor(CloudflareSolver.clearanceScope)
                .addInterceptor { chain ->
                    val req = chain.request()
                    val ok = req.header("Cookie")?.contains("cf_clearance=fresh") == true && req.header("User-Agent") == "EdgeWV/130"
                    Response.Builder().request(req).protocol(Protocol.HTTP_1_1)
                        .code(if (ok) 200 else 403).message("m")
                        .header("server", "cloudflare")
                        .apply { if (!ok) header("cf-mitigated", "challenge") }
                        .body((if (ok) "ok" else "challenge").toResponseBody()).build()
                }.build()

            client.newCall(Request.Builder().url("https://site.test/watch").build()).execute().use {
                assertEquals(200, it.code)
            }

            assertEquals("EdgeWV/130", WebViewResolver.webViewUserAgent)
            assertEquals("fresh", killer.savedCookies["site.test"]?.get("cf_clearance"))

            val sameOrigin = CloudflareKiller().getCookieHeaders("https://site.test/stream.m3u8")
            assertEquals("EdgeWV/130", sameOrigin["user-agent"])
            assertTrue(sameOrigin["cookie"].orEmpty().contains("cf_clearance=fresh"))

            val wrongScheme = CloudflareKiller().getCookieHeaders("http://site.test/stream.m3u8")
            assertNull(wrongScheme["cookie"], "HTTPS clearance must not leak onto HTTP")
            val wrongPort = CloudflareKiller().getCookieHeaders("https://site.test:8443/stream.m3u8")
            assertNull(wrongPort["cookie"], "443 clearance must not leak onto 8443")

            now += 120_000L
            val expired = CloudflareKiller().getCookieHeaders("https://site.test/stream.m3u8")
            assertNull(expired["cookie"], "expired clearance must not be returned")
        } finally {
            responder.interrupt()
            responder.join(2_000)
            dir.deleteRecursively()
        }
    }

    @Test
    fun `parseCookieMap parses key-value pairs and ignores malformed entries`() {
        assertEquals(
            mapOf("cf_clearance" to "a=b", "session" to "42"),
            CloudflareKiller.parseCookieMap("cf_clearance=a=b; ignored; session=42"),
        )
        assertEquals(emptyMap(), CloudflareKiller.parseCookieMap("no-equals"))
    }

    @Test
    fun `browserOnly clearance yields no cookie header and intercept warns only when verification is off`() {
        val dir = Files.createTempDirectory("cs-cfkiller-bo-").toFile()
        CloudflareSolver.exchangeDir = dir
        val answered = mutableSetOf<String>()
        val responder = thread(isDaemon = true) {
            while (!Thread.currentThread().isInterrupted) {
                val req = dir.listFiles()?.firstOrNull { it.name.startsWith("request-") && it.name.endsWith(".txt") }
                if (req != null && answered.add(req.name)) {
                    val id = req.name.removePrefix("request-").removeSuffix(".txt")
                    writeAtomically(dir, "result-$id.txt", "ok=true\nuserAgent=EdgeWV/131\ntransport=browser\n")
                }
                val fetch = dir.listFiles()?.firstOrNull { it.name.startsWith("fetch-") && it.name.endsWith(".txt") }
                if (fetch != null && answered.add(fetch.name)) {
                    val id = fetch.name.removePrefix("fetch-").removeSuffix(".txt")
                    writeAtomically(
                        dir,
                        "fetchresult-$id.txt",
                        "ok=true\nstatus=200\nheader=Content-Type: text/plain\nbody=b2s=\n",
                    )
                }
                try {
                    Thread.sleep(20)
                } catch (_: InterruptedException) {
                    break
                }
            }
        }
        try {
            val killer = CloudflareKiller()
            val client = OkHttpClient.Builder()
                .addInterceptor(CloudflareSolver.interceptor)
                .addInterceptor(killer)
                .addInterceptor { chain ->
                    Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1)
                        .code(403).message("m")
                        .header("server", "cloudflare").header("cf-mitigated", "challenge")
                        .body("challenge".toResponseBody()).build()
                }.build()
            client.newCall(Request.Builder().url("https://bo.test/home").build()).execute().use {
                assertEquals(200, it.code)
            }
            val headers = killer.getCookieHeaders("https://bo.test/video")
            assertNull(headers["cookie"], "browserOnly origin has no cookies to export")
            assertEquals("EdgeWV/131", headers["user-agent"])
        } finally {
            responder.interrupt()
            responder.join(2_000)
            dir.deleteRecursively()
        }

        // When verification is off (exchangeDir == null), intercept logs the fallback warning on 403/503 cloudflare.
        CloudflareSolver.exchangeDir = null
        val originalErr = System.err
        val errBuf = java.io.ByteArrayOutputStream()
        System.setErr(java.io.PrintStream(errBuf, true, "UTF-8"))
        try {
            val offlineClient = OkHttpClient.Builder()
                .addInterceptor(CloudflareKiller())
                .addInterceptor { chain ->
                    Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1)
                        .code(503).message("m").header("Server", "cloudflare-nginx")
                        .body("challenge".toResponseBody()).build()
                }.build()
            offlineClient.newCall(Request.Builder().url("https://offline.test/").build()).execute().use {
                assertEquals(503, it.code)
            }
        } finally {
            System.setErr(originalErr)
        }
        assertTrue(errBuf.toString("UTF-8").contains("cannot be solved without a browser"))
    }

    @Test
    fun `the warning without verification names the site that answered, not the one that sent the request on to it`() {
        val captured = java.io.ByteArrayOutputStream()
        val original = System.err
        System.setErr(java.io.PrintStream(captured, true, "UTF-8"))
        try {
            val client = OkHttpClient.Builder()
                .addInterceptor(CloudflareKiller())
                .addInterceptor { chain ->
                    val landed = chain.request().newBuilder().url("https://new.test/").build()
                    Response.Builder().request(landed).protocol(Protocol.HTTP_1_1)
                        .code(403).message("m").header("Server", "cloudflare")
                        .body("challenge".toResponseBody()).build()
                }.build()
            client.newCall(Request.Builder().url("https://old.test/").build()).execute().close()
        } finally {
            System.setErr(original)
        }
        assertTrue("Cloudflare challenge on new.test:" in captured.toString("UTF-8"), captured.toString("UTF-8"))
    }

    @Test
    fun `exposes TAG and stable companion constants and handles concurrent savedCookies safely`() {
        assertEquals("CloudflareKiller", CloudflareKiller.TAG)
        assertEquals(Int::class.javaPrimitiveType, CloudflareKiller::class.java.getDeclaredField("\$stable").type)

        val killer = CloudflareKiller()
        val threads = 8
        val iterations = 100
        val start = CountDownLatch(1)
        val done = CountDownLatch(threads)
        val failure = AtomicReference<Throwable?>(null)

        for (t in 0 until threads) {
            thread(isDaemon = true) {
                try {
                    start.await(5, TimeUnit.SECONDS)
                    for (i in 0 until iterations) {
                        val host = "host$t.example.test"
                        killer.savedCookies[host] = mapOf("cf_clearance" to "tok_${t}_$i")
                        val headers = killer.getCookieHeaders("https://$host/watch/$i")
                        val cookie = headers["cookie"].orEmpty()
                        if (!cookie.contains("cf_clearance=tok_${t}_$i")) {
                            throw AssertionError("missing expected cookie for $host: $cookie")
                        }
                    }
                } catch (error: Throwable) {
                    failure.compareAndSet(null, error)
                } finally {
                    done.countDown()
                }
            }
        }

        start.countDown()
        assertTrue(done.await(15, TimeUnit.SECONDS))
        assertNull(failure.get(), "concurrent CloudflareKiller failed: ${failure.get()}")
    }
}
