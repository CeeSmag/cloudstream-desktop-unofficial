package sidecar

import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.utils.DrmExtractorLink
import com.lagradost.cloudstream3.utils.ExtractorLink
import com.sun.net.httpserver.HttpServer
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import okhttp3.Dns
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import java.io.ByteArrayOutputStream
import java.net.InetAddress
import java.net.InetSocketAddress
import java.util.Base64
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class VideoInterceptionTest {
    @Test
    fun `provider video interceptor injects header seen by origin and streams chunks`() {
        val seenHeader = AtomicReference<String?>(null)
        val seenRange = AtomicReference<String?>(null)
        val payload = ByteArray(18_000) { idx -> (idx % 251).toByte() }
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/stream") { exchange ->
            seenHeader.set(exchange.requestHeaders.getFirst("X-Hook-Token"))
            seenRange.set(exchange.requestHeaders.getFirst("Range"))
            exchange.responseHeaders.add("Content-Type", "video/mp4")
            exchange.sendResponseHeaders(200, payload.size.toLong())
            exchange.responseBody.use { it.write(payload) }
        }
        server.start()
        try {
            val capturedLink = AtomicReference<ExtractorLink?>(null)
            val provider = object : MainAPI() {
                override var name = "SampleCine"
                override fun getVideoInterceptor(extractorLink: ExtractorLink): Interceptor {
                    capturedLink.set(extractorLink)
                    return Interceptor { chain ->
                        val next = chain.request().newBuilder()
                            .header("X-Hook-Token", "from-${extractorLink.name}")
                            .build()
                        chain.proceed(next)
                    }
                }
            }
            val hooks = VideoInterception(
                findProvider = { if (it == provider.name) provider else null },
                baseClient = { OkHttpClient() },
            )
            val linkJson = replyMapper.readTree(
                """{"source":"SampleCine","name":"Main","url":"http://127.0.0.1:${server.address.port}/stream",
                    "referer":"https://samplecine.example/","quality":1080,"headers":{"X-Base":"1"},
                    "type":"M3U8","kid":"a2lk","key":"a2V5","extractorData":"tok-1"}""",
            )
            val opened = assertNotNull(hooks.openVideoInterceptor(linkJson))
            assertTrue(capturedLink.get() is DrmExtractorLink, "DRM link fields rebuild DrmExtractorLink")

            val head = hooks.interceptedFetch(
                opened.id,
                "http://127.0.0.1:${server.address.port}/stream",
                listOf("X-Base" to "1"),
                "bytes=0-",
            )
            assertEquals(200, head.status)
            assertEquals("from-Main", seenHeader.get())
            assertEquals("bytes=0-", seenRange.get())

            val received = ByteArrayOutputStream()
            while (true) {
                val chunk = hooks.readBody(head.bodyId, 4096)
                if (chunk.eof) break
                received.write(Base64.getDecoder().decode(chunk.data))
            }
            assertContentEquals(payload, received.toByteArray())
            assertEquals(0, hooks.activeBodies(), "EOF auto-closes the body handle")

            hooks.closeVideoInterceptor(opened.id)
            assertEquals(0, hooks.activeInterceptors())
            assertFailsWith<IllegalStateException> {
                hooks.interceptedFetch(opened.id, "http://127.0.0.1:${server.address.port}/stream", emptyList(), null)
            }
        } finally {
            server.stop(0)
        }
    }

    @Test
    fun `returns null when provider is absent or returns no interceptor`() {
        val plainProvider = object : MainAPI() {
            override var name = "PlainTube"
        }
        val hooks = VideoInterception(
            findProvider = { if (it == plainProvider.name) plainProvider else null },
            baseClient = { OkHttpClient() },
        )
        val linkJson = replyMapper.readTree("""{"source":"PlainTube","url":"https://plain.example/v.mp4"}""")
        assertNull(hooks.openVideoInterceptor(linkJson))
        val missingJson = replyMapper.readTree("""{"source":"Missing","url":"https://plain.example/v.mp4"}""")
        assertNull(hooks.openVideoInterceptor(missingJson))
    }

    @Test
    fun `verifier job runs when extractorData is present, cancels cleanly, and ignores NotImplementedError`() {
        val started = CountDownLatch(1)
        val cancelled = CountDownLatch(1)
        val receivedData = AtomicReference<String?>(null)
        val provider = object : MainAPI() {
            override var name = "SampleCine"
            override suspend fun extractorVerifierJob(extractorData: String?) {
                receivedData.set(extractorData)
                started.countDown()
                try {
                    delay(60_000)
                } catch (e: CancellationException) {
                    cancelled.countDown()
                    throw e
                }
            }
        }
        val unimplemented = object : MainAPI() {
            override var name = "DefaultTube"
        }
        val hooks = VideoInterception(
            findProvider = { name ->
                when (name) {
                    provider.name -> provider
                    unimplemented.name -> unimplemented
                    else -> null
                }
            },
            baseClient = { OkHttpClient() },
        )

        // Null extractorData starts nothing.
        val noData = replyMapper.readTree("""{"source":"SampleCine","url":"https://a","extractorData":null}""")
        assertNull(hooks.startVerifierJob(noData))

        // Real verifier job starts and cancels.
        val withData = replyMapper.readTree("""{"source":"SampleCine","url":"https://a","extractorData":"keep-99"}""")
        val job = assertNotNull(hooks.startVerifierJob(withData))
        assertTrue(started.await(5, TimeUnit.SECONDS))
        assertEquals("keep-99", receivedData.get())
        hooks.cancelVerifierJob(job.id)
        assertTrue(cancelled.await(5, TimeUnit.SECONDS))
        assertEquals(0, hooks.activeVerifierJobs())

        // Provider without override throws NotImplementedError silently and cleans up.
        val defaultData = replyMapper.readTree("""{"source":"DefaultTube","url":"https://a","extractorData":"x"}""")
        val defaultJob = assertNotNull(hooks.startVerifierJob(defaultData))
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (hooks.activeVerifierJobs() > 0 && System.nanoTime() < deadline) {
            Thread.sleep(10)
        }
        assertEquals(0, hooks.activeVerifierJobs())
        hooks.cancelVerifierJob(defaultJob.id)
    }

    @Test
    fun `unload cleanup and idle sweep close open interceptors, bodies, and verifier jobs`() {
        val now = AtomicLong(1_000L)
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/slow") { exchange ->
            val data = ByteArray(1024) { 7 }
            exchange.sendResponseHeaders(200, data.size.toLong())
            exchange.responseBody.use { it.write(data) }
        }
        server.start()
        try {
            val provider = object : MainAPI() {
                override var name = "SampleCine"
                override fun getVideoInterceptor(extractorLink: ExtractorLink) = Interceptor { it.proceed(it.request()) }
                override suspend fun extractorVerifierJob(extractorData: String?) {
                    delay(60_000)
                }
            }
            val hooks = VideoInterception(
                findProvider = { if (it == provider.name) provider else null },
                baseClient = { OkHttpClient() },
                clock = { now.get() },
                idleInterceptorMs = 5_000L,
                idleBodyMs = 1_000L,
            )
            val linkJson = replyMapper.readTree(
                """{"source":"SampleCine","url":"http://127.0.0.1:${server.address.port}/slow","extractorData":"d"}""",
            )
            val opened = assertNotNull(hooks.openVideoInterceptor(linkJson))
            hooks.interceptedFetch(opened.id, "http://127.0.0.1:${server.address.port}/slow", emptyList(), null)
            hooks.startVerifierJob(linkJson)
            assertEquals(1, hooks.activeInterceptors())
            assertEquals(1, hooks.activeBodies())
            assertEquals(1, hooks.activeVerifierJobs())

            // Idle sweep reaps body after 1s, interceptor after 5s.
            now.addAndGet(1_500L)
            hooks.sweepIdle()
            assertEquals(0, hooks.activeBodies())
            assertEquals(1, hooks.activeInterceptors())

            now.addAndGet(5_000L)
            hooks.sweepIdle()
            assertEquals(0, hooks.activeInterceptors())

            // Provider unload cleans remaining verifier job and freshly opened interceptor.
            val opened2 = assertNotNull(hooks.openVideoInterceptor(linkJson))
            assertEquals(1, hooks.activeInterceptors())
            hooks.cleanupForProviders(setOf("SampleCine"))
            assertEquals(0, hooks.activeInterceptors())
            assertEquals(0, hooks.activeVerifierJobs())
            hooks.closeVideoInterceptor(opened2.id)
        } finally {
            server.stop(0)
        }
    }

    @Test
    fun `race concurrent reads and close never hang or leak handles`() {
        val payload = ByteArray(128 * 1024) { idx -> (idx % 199).toByte() }
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/chunk") { exchange ->
            exchange.sendResponseHeaders(200, payload.size.toLong())
            exchange.responseBody.use { it.write(payload) }
        }
        server.start()
        val pool = Executors.newFixedThreadPool(8)
        try {
            val provider = object : MainAPI() {
                override var name = "SampleCine"
                override fun getVideoInterceptor(extractorLink: ExtractorLink) = Interceptor { it.proceed(it.request()) }
            }
            val hooks = VideoInterception(
                findProvider = { if (it == provider.name) provider else null },
                baseClient = { OkHttpClient() },
            )
            val linkJson = replyMapper.readTree(
                """{"source":"SampleCine","url":"http://127.0.0.1:${server.address.port}/chunk"}""",
            )
            val unexpected = AtomicReference<Throwable?>(null)
            val completedRounds = AtomicInteger(0)
            repeat(24) { round ->
                val opened = assertNotNull(hooks.openVideoInterceptor(linkJson))
                val head = hooks.interceptedFetch(
                    opened.id,
                    "http://127.0.0.1:${server.address.port}/chunk",
                    emptyList(),
                    null,
                )
                val gate = CountDownLatch(1)
                val done = CountDownLatch(4)
                val closedFlag = AtomicBoolean(false)
                repeat(3) {
                    pool.submit {
                        try {
                            gate.await()
                            while (!closedFlag.get()) {
                                val chunk = hooks.readBody(head.bodyId, 1024)
                                if (chunk.eof) break
                            }
                        } catch (_: Exception) {
                            // Expected when closed concurrently.
                        } catch (t: Throwable) {
                            unexpected.compareAndSet(null, t)
                        } finally {
                            done.countDown()
                        }
                    }
                }
                pool.submit {
                    try {
                        gate.await()
                        if (round % 2 == 0) Thread.sleep(1)
                        closedFlag.set(true)
                        hooks.closeVideoInterceptor(opened.id)
                    } catch (t: Throwable) {
                        unexpected.compareAndSet(null, t)
                    } finally {
                        done.countDown()
                    }
                }
                gate.countDown()
                assertTrue(done.await(10, TimeUnit.SECONDS), "round $round hung")
                hooks.closeVideoInterceptor(opened.id)
                completedRounds.incrementAndGet()
            }
            assertNull(unexpected.get())
            assertEquals(24, completedRounds.get())
            assertEquals(0, hooks.activeInterceptors())
            assertEquals(0, hooks.activeBodies())
        } finally {
            pool.shutdownNow()
            server.stop(0)
        }
    }

    @Test
    fun `openDirectTlsClient fetches without a provider and cleans up on close`() {
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/playlist.m3u8") { exchange ->
            val body = "#EXTM3U\n#EXTINF:4.0,\nseg0.ts\n".toByteArray()
            exchange.responseHeaders.add("Content-Type", "application/vnd.apple.mpegurl")
            exchange.sendResponseHeaders(200, body.size.toLong())
            exchange.responseBody.use { it.write(body) }
        }
        server.start()
        try {
            val hooks = VideoInterception(
                findProvider = { null },
                baseClient = { OkHttpClient() },
            )
            val opened = hooks.openDirectTlsClient()
            assertTrue(opened.id.startsWith("tls-"))
            assertEquals(1, hooks.activeInterceptors())

            val head = hooks.interceptedFetch(
                opened.id,
                "http://127.0.0.1:${server.address.port}/playlist.m3u8",
                listOf("Referer" to "https://stream.example.test/"),
                null,
            )
            assertEquals(200, head.status)
            val chunk = hooks.readBody(head.bodyId, 4096)
            assertTrue(String(Base64.getDecoder().decode(chunk.data)).startsWith("#EXTM3U"))
            val eof = hooks.readBody(head.bodyId, 4096)
            assertTrue(eof.eof)

            hooks.closeVideoInterceptor(opened.id)
            assertEquals(0, hooks.activeInterceptors())
            assertEquals(0, hooks.activeBodies())
        } finally {
            server.stop(0)
        }
    }

    @Test
    fun `ipv4PreferredDns puts ipv4 first preserves ipv6 only and propagates guard failures`() {
        val v6 = InetAddress.getByName("2001:db8::1")
        val v4 = InetAddress.getByName("198.51.100.10")
        val mixed = ipv4PreferredDns(Dns { listOf(v6, v4) }).lookup("cdn.example.test")
        assertEquals(listOf(v4, v6), mixed)

        val v6Only = ipv4PreferredDns(Dns { listOf(v6) }).lookup("ipv6.example.test")
        assertEquals(listOf(v6), v6Only)

        val guarded = ipv4PreferredDns(Dns { throw SecurityException("blocked private address") })
        assertFailsWith<SecurityException> { guarded.lookup("localhost") }
    }
}
