package sidecar

import com.lagradost.cloudstream3.DownloaderTestImpl
import com.lagradost.runtime.loader.stubs.CloudflareSolver
import com.sun.net.httpserver.HttpServer
import okhttp3.OkHttpClient
import org.schabi.newpipe.extractor.NewPipe
import org.schabi.newpipe.extractor.downloader.Request
import org.schabi.newpipe.extractor.exceptions.ReCaptchaException
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.ProxySelector
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertSame
import kotlin.test.assertTrue

/**
 * The library's YouTube extractor reads through NewPipe, which needs a downloader before its first
 * request. Without one every YouTube address (title trailers, most of all) failed at once with
 * "downloader is null" and the title page offered no trailer.
 */
class NewPipeSetupTest {
    @Test
    fun `sidecar startup gives NewPipe the guarded downloader`() {
        // Startup also installs the process-wide network guard, which refuses loopback; put the
        // previous proxy selector back so the local test servers of later tests keep working.
        val previousSelector = ProxySelector.getDefault()
        try {
            installRuntime()
        } finally {
            ProxySelector.setDefault(previousSelector)
        }

        val downloader = NewPipe.getDownloader()
        assertNotNull(downloader, "the YouTube extractor fails with 'downloader is null' without one")
        assertSame(DownloaderTestImpl.getInstance(), downloader)
    }

    @Test
    fun `setting up again keeps the one downloader`() {
        DownloaderTestImpl.forgetInstanceForTests()
        NewPipeSetup.install()
        val first = NewPipe.getDownloader()
        NewPipeSetup.install()
        assertSame(first, NewPipe.getDownloader())
        assertSame(DownloaderTestImpl.getInstance(), first)
    }

    @Test
    fun `the downloader goes through the plugin network guard`() {
        val client = DownloaderTestImpl.getInstance().client
        assertFalse(client.fastFallback, "fastFallback must stay off for AppContainer safety")
        assertTrue(client.interceptors.contains(CloudflareSolver.interceptor))
        assertRefused("loopback must be refused") {
            DownloaderTestImpl.getInstance().execute(Request.newBuilder().get("http://127.0.0.1:9/x").build())
        }
        assertRefused("a private LAN address must be refused") {
            DownloaderTestImpl.getInstance().execute(Request.newBuilder().get("http://10.0.0.1/x").build())
        }
    }

    @Test
    fun `execute sends the browser agent, headers and body and reads the answer`() {
        val seenAgent = AtomicReference<String>()
        val seenAccept = AtomicReference<List<String>>()
        val seenBody = AtomicReference<String>()
        withServer("/page") { exchange ->
            seenAgent.set(exchange.requestHeaders.getFirst("User-Agent"))
            seenAccept.set(exchange.requestHeaders["Accept"])
            seenBody.set(exchange.requestBody.readBytes().decodeToString())
            val answer = "hello".toByteArray()
            exchange.responseHeaders.add("X-Answer", "yes")
            exchange.sendResponseHeaders(200, answer.size.toLong())
            exchange.responseBody.use { it.write(answer) }
        }.use { server ->
            val request = Request.newBuilder()
                .post(server.url("/page"), "query".toByteArray())
                .headers(mapOf("Accept" to listOf("a", "b")))
                .build()

            val response = unguarded().execute(request)

            assertEquals(200, response.responseCode())
            assertEquals("hello", response.responseBody())
            assertEquals("yes", response.getHeader("X-Answer"))
            assertEquals(server.url("/page"), response.latestUrl())
            assertTrue(seenAgent.get().startsWith("Mozilla/5.0"), "got ${seenAgent.get()}")
            assertEquals(listOf("a", "b"), seenAccept.get())
            assertEquals("query", seenBody.get())
        }
    }

    @Test
    fun `too many requests is a reCaptcha challenge as in the official app`() {
        withServer("/busy") { exchange ->
            exchange.sendResponseHeaders(429, -1)
            exchange.close()
        }.use { server ->
            assertFailsWith<ReCaptchaException> {
                unguarded().execute(Request.newBuilder().get(server.url("/busy")).build())
            }
        }
    }

    @Test
    fun `an answer over the size limit is refused`() {
        withServer("/big") { exchange ->
            val answer = ByteArray(2_048) { 'x'.code.toByte() }
            exchange.sendResponseHeaders(200, answer.size.toLong())
            exchange.responseBody.use { it.write(answer) }
        }.use { server ->
            val small = DownloaderTestImpl.forClient(localClient(), maxResponseBytes = 1_024)
            assertFailsWith<IOException> {
                small.execute(Request.newBuilder().get(server.url("/big")).build())
            }
        }
    }

    @Test
    fun `an answer at the size limit is read whole`() {
        withServer("/exact") { exchange ->
            val answer = ByteArray(1_024) { 'y'.code.toByte() }
            exchange.sendResponseHeaders(200, answer.size.toLong())
            exchange.responseBody.use { it.write(answer) }
        }.use { server ->
            val exact = DownloaderTestImpl.forClient(localClient(), maxResponseBytes = 1_024)
            val response = exact.execute(Request.newBuilder().get(server.url("/exact")).build())
            assertEquals(1_024, response.responseBody().length)
        }
    }

    @Test
    fun `many threads setting up at once share one downloader`() {
        val threads = 16
        repeat(200) {
            // Each round races the first creation again; without the lock two threads build two.
            DownloaderTestImpl.forgetInstanceForTests()
            val seen = Collections.synchronizedSet(HashSet<Int>())
            val start = CountDownLatch(1)
            val pool = Executors.newFixedThreadPool(threads)
            try {
                repeat(threads) { index ->
                    pool.execute {
                        start.await()
                        if (index % 2 == 0) NewPipeSetup.install()
                        seen.add(System.identityHashCode(DownloaderTestImpl.getInstance()))
                    }
                }
                start.countDown()
            } finally {
                pool.shutdown()
                assertTrue(pool.awaitTermination(10, TimeUnit.SECONDS), "setting up must not deadlock")
            }
            assertEquals(1, seen.size, "every thread must get the same downloader")
            assertSame(DownloaderTestImpl.getInstance(), NewPipe.getDownloader())
        }
    }

    private fun unguarded() = DownloaderTestImpl.forClient(localClient())

    /** A plain client for the local test server (the guarded one refuses loopback). */
    private fun localClient() = OkHttpClient.Builder().proxy(Proxy.NO_PROXY).build()

    private class LocalServer(private val server: HttpServer) : AutoCloseable {
        fun url(path: String) = "http://127.0.0.1:${server.address.port}$path"
        override fun close() = server.stop(0)
    }

    private fun withServer(
        path: String,
        handler: (com.sun.net.httpserver.HttpExchange) -> Unit,
    ): LocalServer {
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext(path) { exchange -> handler(exchange) }
        server.start()
        return LocalServer(server)
    }

    /** As an `IOException`: whoever waits for a call hears of no other kind. */
    private fun assertRefused(why: String, call: () -> Unit) =
        assertTrue(assertFailsWith<IOException>(why, call).message.orEmpty().endsWith("is blocked!"), why)
}
