package sidecar

import com.fasterxml.jackson.databind.JsonNode
import java.util.Collections
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Race tests for [CallRunner]: many calls at once, cancels that meet a call's own end, exclusive
 * methods next to shared ones. Each checks something that must hold for every interleaving.
 */
class CallRunnerTest {
    /** Every line written, and whether two writers were ever inside the output at once. */
    private class Output {
        val lines: MutableList<String> = Collections.synchronizedList(mutableListOf())
        private val inside = AtomicInteger()
        @Volatile var overlapped = false

        fun write(line: String) {
            if (inside.incrementAndGet() > 1) overlapped = true
            // Half a line, a pause, the rest: two unguarded writers would mix their lines here.
            Thread.yield()
            lines += line
            inside.decrementAndGet()
        }

        fun replies(): List<JsonNode> = synchronized(lines) { lines.map { replyMapper.readTree(it) } }

        fun replyTo(id: Int): JsonNode? = replies().firstOrNull { it["id"]?.asInt() == id }

        fun awaitReplyTo(id: Int, seconds: Long = 10): JsonNode {
            val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(seconds)
            while (System.nanoTime() < until) {
                replyTo(id)?.let { return it }
                Thread.sleep(2)
            }
            fail("no reply to $id within $seconds s")
        }
    }

    /** Room for `calls` waiting at once, so a flood of calls is never answered Busy. */
    private fun roomFor(calls: Int) = CallLimits(waiting = calls)

    private fun request(id: Int, method: String, extra: String = "") =
        """{"id":$id,"method":"$method","params":{$extra}}"""

    @Test
    fun `every call of many threads is answered exactly once on a whole line of its own`() {
        val output = Output()
        val runner = CallRunner({ request ->
            Thread.sleep(Random.nextLong(0, 3))
            "answer-${request.id}"
        }, output::write, roomFor(8 * 150))
        val senders = 8
        val perSender = 150
        val pool = Executors.newFixedThreadPool(senders)
        val ready = CountDownLatch(1)
        repeat(senders) { sender ->
            pool.execute {
                ready.await()
                repeat(perSender) { n -> runner.accept(request(sender * perSender + n, "search")) }
            }
        }
        ready.countDown()
        pool.shutdown()
        assertTrue(pool.awaitTermination(30, TimeUnit.SECONDS))
        val total = senders * perSender
        val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (output.lines.size < total && System.nanoTime() < until) Thread.sleep(5)
        val replies = output.replies()
        assertEquals(total, replies.size, "one reply per call")
        val ids = replies.map { it["id"].asInt() }
        assertEquals(total, ids.toSet().size, "no call answered twice")
        replies.forEach { assertEquals("answer-${it["id"].asInt()}", it["result"]?.asText(), "reply $it") }
        assertTrue(!output.overlapped, "two replies were written at the same time")
    }

    @Test
    fun `a slow call does not hold back the calls sent after it`() {
        val output = Output()
        val release = CountDownLatch(1)
        val runner = CallRunner({ request ->
            if (request.method == "load") release.await()
            request.method
        }, output::write)
        runner.accept(request(1, "load"))
        runner.accept(request(2, "search"))
        assertEquals("search", output.awaitReplyTo(2)["result"].asText())
        assertEquals(null, output.replyTo(1), "the slow call is still running")
        release.countDown()
        assertEquals("load", output.awaitReplyTo(1)["result"].asText())
    }

    @Test
    fun `a cancelled call is answered Cancelled once and its thread is interrupted`() {
        val output = Output()
        val started = CountDownLatch(1)
        val interrupted = CountDownLatch(1)
        val runner = CallRunner({ _ ->
            started.countDown()
            try {
                Thread.sleep(TimeUnit.MINUTES.toMillis(5))
            } catch (stop: InterruptedException) {
                interrupted.countDown()
                throw stop
            }
        }, output::write)
        runner.accept(request(7, "load"))
        assertTrue(started.await(10, TimeUnit.SECONDS))
        runner.accept(request(8, CANCEL_METHOD, "\"id\":7"))
        assertTrue(interrupted.await(10, TimeUnit.SECONDS), "the plugin's work was not stopped")
        assertEquals(CANCELLED_ERROR, output.awaitReplyTo(7)["error"]["type"].asText())
        assertTrue(output.awaitReplyTo(8).has("result"), "the cancel itself is answered")
        Thread.sleep(50)
        assertEquals(1, output.replies().count { it["id"].asInt() == 7 }, "the call was answered twice")
        assertEquals(0, runner.running())
    }

    @Test
    fun `a cancel that meets the call's own end still answers the call exactly once`() {
        val output = Output()
        val runner = CallRunner({ _ -> Thread.yield(); "done" }, output::write)
        val rounds = 400
        val pool = Executors.newFixedThreadPool(2)
        repeat(rounds) { round ->
            val both = CountDownLatch(1)
            val call = pool.submit { both.await(); runner.accept(request(round, "search")) }
            val cancel = pool.submit { both.await(); runner.accept(request(rounds + round, CANCEL_METHOD, "\"id\":$round")) }
            both.countDown()
            call.get(10, TimeUnit.SECONDS)
            cancel.get(10, TimeUnit.SECONDS)
        }
        pool.shutdown()
        val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(20)
        while (output.lines.size < rounds * 2 && System.nanoTime() < until) Thread.sleep(5)
        val counts = output.replies().groupingBy { it["id"].asInt() }.eachCount()
        (0 until rounds).forEach { assertEquals(1, counts[it], "call $it answered ${counts[it]} times") }
        assertEquals(rounds * 2, output.lines.size)
    }

    @Test
    fun `an exclusive method runs alone and waits for the calls in progress`() {
        val output = Output()
        val shared = AtomicInteger()
        val exclusive = AtomicInteger()
        val clashes = ConcurrentHashMap.newKeySet<String>()
        val runner = CallRunner({ request ->
            val mine = if (request.method in EXCLUSIVE_METHODS) exclusive else shared
            mine.incrementAndGet()
            if (exclusive.get() > 1 || (exclusive.get() == 1 && shared.get() > 0)) clashes += "${request.id}"
            Thread.sleep(Random.nextLong(0, 2))
            if (exclusive.get() > 1 || (exclusive.get() == 1 && shared.get() > 0)) clashes += "${request.id}"
            mine.decrementAndGet()
            null
        }, output::write, roomFor(600))
        val methods = listOf("search", "load", "load_extension", "main_page", "unload_extension", "save_plugin_settings")
        val total = 600
        repeat(total) { runner.accept(request(it, methods[it % methods.size])) }
        val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (output.lines.size < total && System.nanoTime() < until) Thread.sleep(5)
        assertEquals(total, output.lines.size)
        assertTrue(clashes.isEmpty(), "an exclusive call ran next to another call: $clashes")
    }

    @Test
    fun `ping is answered while an exclusive call is running`() {
        val output = Output()
        val release = CountDownLatch(1)
        val runner = CallRunner({ request ->
            if (request.method == "load_extension") release.await()
            if (request.method == "ping") "pong" else null
        }, output::write)
        runner.accept(request(1, "load_extension"))
        runner.accept(request(2, "ping"))
        assertEquals("pong", output.awaitReplyTo(2)["result"].asText())
        release.countDown()
        output.awaitReplyTo(1)
    }

    @Test
    fun `a call beyond the running and waiting places is answered Busy at once`() {
        val output = Output()
        val release = CountDownLatch(1)
        val runner = CallRunner({ _ -> release.await(); "late" }, output::write, CallLimits(running = 1, waiting = 1))
        runner.accept(request(1, "search"))
        runner.accept(request(2, "search"))
        runner.accept(request(3, "search"))
        assertEquals(BUSY_ERROR, output.awaitReplyTo(3)["error"]["type"].asText())
        release.countDown()
        assertEquals("late", output.awaitReplyTo(1)["result"].asText())
        assertEquals("late", output.awaitReplyTo(2)["result"].asText())
    }

    @Test
    fun `an unreadable line and a failing call are answered with an error`() {
        val output = Output()
        val runner = CallRunner({ _ -> error("plugin broke") }, output::write)
        runner.accept("not json")
        runner.accept(request(4, "search"))
        assertEquals("IllegalStateException", output.awaitReplyTo(4)["error"]["type"].asText())
        assertTrue(output.replies().any { it["id"].isNull && it.has("error") })
    }
}
