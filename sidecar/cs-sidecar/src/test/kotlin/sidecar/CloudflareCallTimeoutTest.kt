package sidecar

import com.lagradost.runtime.loader.stubs.CloudflareSolver
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import java.io.File
import java.io.IOException
import java.io.InterruptedIOException
import java.nio.file.Files
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

/**
 * A plugin gives each request its own time limit (OkHttp's call timeout; a common plugin helper uses 10 s).
 * That is a budget for network work. A Cloudflare check may wait for the viewer and was never asked for by the
 * plugin (the solver sits on every client), so its wait must not use up that budget: the limit is paused while
 * the app is asked and starts again, whole, for the retry. A request already out of time, or cancelled, stays so.
 */
class CloudflareCallTimeoutTest {
    private lateinit var exchange: File

    private val passed = "ok=true\nuserAgent=Agent/9\ncookie=cf_clearance=ok\n"

    @BeforeTest
    fun setUp() {
        exchange = Files.createTempDirectory("cs_cf_timeout").toFile()
        CloudflareSolver.reset()
        CloudflareSolver.exchangeDir = exchange
        CloudflareSolver.solveTimeoutMs = 10_000
        CloudflareSolver.declineMemoryMs = 60_000
    }

    @AfterTest
    fun tearDown() {
        CloudflareSolver.exchangeDir = null
        CloudflareSolver.reset()
        exchange.deleteRecursively()
    }

    /** Answers every verification request after [delayMs], like a check the viewer takes a while to pass. */
    private class SlowApp(val exchange: File, val answer: String, val delayMs: Long) {
        val asked = AtomicInteger()
        private val worker = thread(isDaemon = true) {
            val handled = mutableSetOf<String>()
            while (!Thread.currentThread().isInterrupted) {
                exchange.listFiles()?.filter { it.name.startsWith("request-") && it.name.endsWith(".txt") }?.forEach { file ->
                    if (handled.add(file.name)) {
                        asked.incrementAndGet()
                        Thread.sleep(delayMs)
                        File(exchange, "result-" + file.name.removePrefix("request-")).writeText(answer)
                    }
                }
                try {
                    Thread.sleep(20)
                } catch (_: InterruptedException) {
                    return@thread
                }
            }
        }

        fun stop() = worker.interrupt()
    }

    /**
     * Waits like a network read: a cancelled call ends it at once, as a closed socket would.
     */
    private fun readFor(chain: Interceptor.Chain, ms: Long) {
        val until = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(ms)
        while (System.nanoTime() < until) {
            if (chain.call().isCanceled()) throw IOException("Canceled")
            Thread.sleep(10)
        }
    }

    /**
     * A plugin client with a call timeout of [limitMs] in front of a site behind Cloudflare: challenged until
     * the request carries `cf_clearance=ok`. [beforeChallengeMs] delays the challenge without looking at the
     * call, like a challenge that had fully arrived when the limit ran out; [beforeContentMs] is how long the
     * site takes to answer once it accepts the pass (a read, so a cancel ends it).
     */
    private fun client(limitMs: Long, beforeChallengeMs: Long = 0, beforeContentMs: Long = 0): OkHttpClient =
        OkHttpClient.Builder()
            .callTimeout(limitMs, TimeUnit.MILLISECONDS)
            .addInterceptor(CloudflareSolver.interceptor)
            .addInterceptor(CloudflareSolver.clearanceScope)
            .addInterceptor { chain ->
                val accepted = chain.request().header("Cookie").orEmpty().contains("cf_clearance=ok")
                if (accepted) readFor(chain, beforeContentMs) else Thread.sleep(beforeChallengeMs)
                Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1)
                    .code(if (accepted) 200 else 403).message("m").header("server", "cloudflare")
                    .apply { if (!accepted) header("cf-mitigated", "challenge") }
                    .body((if (accepted) "content" else "Just a moment...").toResponseBody()).build()
            }.build()

    private fun request() = Request.Builder().url("https://site.test/api").build()

    @Test
    fun `a check that takes longer than the request's own limit does not cancel the request`() {
        val app = SlowApp(exchange, passed, delayMs = 1_500)
        try {
            val result = client(limitMs = 700).newCall(request()).execute().use { it.code to it.body.string() }
            assertEquals(200 to "content", result)
            assertEquals(1, app.asked.get())
        } finally {
            app.stop()
        }
    }

    @Test
    fun `the retry after the check still has the request's own limit`() {
        val app = SlowApp(exchange, passed, delayMs = 1_000)
        try {
            val startedAt = System.nanoTime()
            val failure = assertFailsWith<IOException> {
                client(limitMs = 700, beforeContentMs = 3_000).newCall(request()).execute().close()
            }
            val tookMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - startedAt)
            assertTrue(failure is InterruptedIOException || failure.message.orEmpty().contains("Canceled"), "$failure")
            // About 1 s of check plus the 0.7 s limit; a fix that dropped the limit would wait the site's 3 s.
            assertTrue(tookMs < 2_900, "the retry was cut off by its own limit, not left to run: ${tookMs}ms")
        } finally {
            app.stop()
        }
    }

    @Test
    fun `a request already out of time before the check is not revived and the app is not asked`() {
        val app = SlowApp(exchange, passed, delayMs = 100)
        try {
            assertFailsWith<InterruptedIOException> {
                client(limitMs = 300, beforeChallengeMs = 800).newCall(request()).execute().close()
            }
            assertEquals(0, app.asked.get(), "a request that has already failed needs no check")
        } finally {
            app.stop()
        }
    }

    @Test
    fun `a request cancelled while it waits for the check still fails`() {
        val app = SlowApp(exchange, passed, delayMs = 1_500)
        val failure = AtomicReference<Throwable?>()
        try {
            val call = client(limitMs = 10_000).newCall(request())
            val caller = thread {
                failure.set(runCatching { call.execute().close() }.exceptionOrNull())
            }
            while (app.asked.get() == 0) Thread.sleep(10)
            call.cancel()
            caller.join(5_000)
            assertTrue(failure.get() is IOException, "a cancelled request must not succeed: ${failure.get()}")
        } finally {
            app.stop()
        }
    }

    /**
     * The viewer has not answered yet when the request is cancelled (its link search was stopped): the request
     * stops waiting at once and withdraws its check, so the app takes the prompt down instead of leaving the
     * viewer to verify a site nobody needs any more.
     */
    @Test
    fun `a request cancelled while the viewer has not answered stops waiting and withdraws its check`() {
        val failure = AtomicReference<Throwable?>()
        val call = client(limitMs = 10_000).newCall(request())
        val caller = thread {
            failure.set(runCatching { call.execute().close() }.exceptionOrNull())
        }
        val asked = waitForRequestFile()
        call.cancel()
        val cancelledAt = System.nanoTime()
        caller.join(5_000)
        val tookMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - cancelledAt)
        assertTrue(failure.get() is IOException, "a cancelled request must not succeed: ${failure.get()}")
        assertTrue(tookMs < 2_000, "the request kept waiting for the viewer after it was cancelled: ${tookMs}ms")
        assertTrue(!asked.exists(), "the check was not withdrawn: ${asked.name} is still there")
    }

    @Test
    fun `a request cancelled while it queues behind another check of its site does not ask the app`() {
        val first = client(limitMs = 10_000).newCall(request())
        val second = client(limitMs = 10_000).newCall(request())
        val failures = java.util.concurrent.ConcurrentHashMap<String, Throwable>()
        val callers = listOf("first" to first, "second" to second).map { (name, call) ->
            thread { runCatching { call.execute().close() }.exceptionOrNull()?.let { failures[name] = it } }
        }
        val asked = waitForRequestFile()
        // The second request is queued behind the first one's check; both are cancelled (their search stopped).
        second.cancel()
        first.cancel()
        callers.forEach { it.join(5_000) }
        assertTrue(failures["first"] is IOException && failures["second"] is IOException, "$failures")
        val left = exchange.listFiles()?.filter { it.name.startsWith("request-") }.orEmpty()
        assertTrue(left.isEmpty(), "no check may be left for the viewer after both requests were cancelled: $left")
        assertTrue(!asked.exists())
    }

    /** The verification request the solver writes for the app (nobody answers it in these tests). */
    private fun waitForRequestFile(): File {
        val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (System.nanoTime() < until) {
            exchange.listFiles()?.firstOrNull { it.name.startsWith("request-") && it.name.endsWith(".txt") }?.let { return it }
            Thread.sleep(10)
        }
        throw AssertionError("the solver never asked the app")
    }
}
