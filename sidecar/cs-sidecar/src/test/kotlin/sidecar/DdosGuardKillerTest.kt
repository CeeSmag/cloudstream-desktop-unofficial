package sidecar

import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.network.DdosGuardKiller
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue

class DdosGuardKillerTest {
    private val originalBaseClient = app.baseClient

    @AfterTest
    fun restoreBaseClient() {
        app.baseClient = originalBaseClient
    }

    @Test
    fun `exposes stable field and passes non-403 responses through without bypass`() {
        assertEquals(Int::class.javaPrimitiveType, DdosGuardKiller::class.java.getDeclaredField("\$stable").type)

        val client = OkHttpClient.Builder()
            .addInterceptor(DdosGuardKiller(alwaysBypass = false))
            .addInterceptor { chain ->
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(200)
                    .message("OK")
                    .body("ok".toResponseBody())
                    .build()
            }
            .build()

        client.newCall(Request.Builder().url("https://example.com/page").build()).execute().use { res ->
            assertEquals(200, res.code)
            assertEquals("ok", res.body.string())
        }
    }

    @Test
    fun `403 closes original response and retries via app baseClient with saved cookies`() {
        val originalClosed = AtomicBoolean(false)
        val seenCookieHeader = AtomicReference<String?>(null)

        app.baseClient = OkHttpClient.Builder()
            .addInterceptor { chain ->
                seenCookieHeader.set(chain.request().header("Cookie"))
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(200)
                    .message("OK")
                    .body("bypassed".toResponseBody())
                    .build()
            }
            .build()

        val killer = DdosGuardKiller(alwaysBypass = false)
        killer.savedCookiesMap["example.com"] = mapOf("__ddg1_" to "tok123")

        val client = OkHttpClient.Builder()
            .addInterceptor(killer)
            .addInterceptor { chain ->
                val rawBody = object : okhttp3.ResponseBody() {
                    override fun contentType() = null
                    override fun contentLength() = 0L
                    override fun source() = okio.Buffer()
                    override fun close() {
                        originalClosed.set(true)
                        super.close()
                    }
                }
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(403)
                    .message("Forbidden")
                    .body(rawBody)
                    .build()
            }
            .build()

        client.newCall(Request.Builder().url("https://example.com/watch").build()).execute().use { res ->
            assertEquals(200, res.code)
            assertEquals("bypassed", res.body.string())
        }
        assertTrue(originalClosed.get(), "403 response body must be closed before retrying")
        assertTrue(seenCookieHeader.get().orEmpty().contains("__ddg1_=tok123"))
    }

    @Test
    fun `alwaysBypass rejects loopback and private hosts via URLStub`() {
        val killer = DdosGuardKiller(alwaysBypass = true)
        val client = OkHttpClient.Builder()
            .addInterceptor(killer)
            .addInterceptor { chain ->
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(200)
                    .message("OK")
                    .body("should not reach".toResponseBody())
                    .build()
            }
            .build()

        for (blockedUrl in listOf(
            "http://127.0.0.1/secret",
            "http://localhost/secret",
            "http://192.168.1.1/admin",
            "http://169.254.169.254/latest/meta-data/",
        )) {
            assertFailsWith<SecurityException>("expected SSRF block for $blockedUrl") {
                client.newCall(Request.Builder().url(blockedUrl).build()).execute().close()
            }
        }
    }

    @Test
    fun `race concurrent savedCookiesMap updates and 403 retries across 8 threads`() {
        app.baseClient = OkHttpClient.Builder()
            .addInterceptor { chain ->
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(200)
                    .message("OK")
                    .body(chain.request().header("Cookie").orEmpty().toResponseBody())
                    .build()
            }
            .build()

        val killer = DdosGuardKiller(alwaysBypass = false)
        val client = OkHttpClient.Builder()
            .addInterceptor(killer)
            .addInterceptor { chain ->
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(403)
                    .message("Forbidden")
                    .body("challenge".toResponseBody())
                    .build()
            }
            .build()

        val threads = 8
        val iterations = 40
        val start = CountDownLatch(1)
        val done = CountDownLatch(threads)
        val failure = AtomicReference<Throwable?>(null)

        for (t in 0 until threads) {
            thread(isDaemon = true) {
                try {
                    start.await(5, TimeUnit.SECONDS)
                    val host = "example.com"
                    for (i in 0 until iterations) {
                        killer.savedCookiesMap[host] = mapOf("__ddg1_" to "v_${t}_$i")
                        client.newCall(Request.Builder().url("https://$host/item/$i").build()).execute().use { res ->
                            if (res.code != 200) {
                                throw AssertionError("expected 200, got ${res.code}")
                            }
                            val body = res.body.string()
                            if (!body.contains("__ddg1_=")) {
                                throw AssertionError("expected cookie in retry body, got: $body")
                            }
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
        assertTrue(done.await(20, TimeUnit.SECONDS))
        assertNull(failure.get(), "concurrent DdosGuardKiller failed: ${failure.get()}")
    }
}
