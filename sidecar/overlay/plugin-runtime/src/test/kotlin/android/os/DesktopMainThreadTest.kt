package android.os

import org.junit.jupiter.api.Test
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** The one thread views live on (RULES.md section 9: race tests for shared state). */
class DesktopMainThreadTest {
    private fun settle() = DesktopMainThread.call({ }, 5_000)

    @Test
    fun `race many threads post and nothing overlaps, is lost, or overtakes its own thread's work`() {
        val threads = 8
        val each = 500
        val inside = AtomicInteger()
        val overlaps = AtomicInteger()
        val seen = Collections.synchronizedList(ArrayList<Pair<Int, Int>>())
        val start = CountDownLatch(1)
        val posters = List(threads) { poster ->
            thread(isDaemon = true) {
                start.await()
                repeat(each) { index ->
                    DesktopMainThread.post {
                        if (inside.incrementAndGet() != 1) overlaps.incrementAndGet()
                        seen += poster to index
                        inside.decrementAndGet()
                    }
                }
            }
        }
        start.countDown()
        posters.forEach { it.join(10_000) }
        settle()
        assertEquals(0, overlaps.get())
        assertEquals(threads * each, seen.size)
        for (poster in 0 until threads) {
            assertEquals((0 until each).toList(), seen.filter { it.first == poster }.map { it.second })
        }
    }

    @Test
    fun `work that outlasts the wait of its caller runs once`() {
        val runs = AtomicInteger()
        val hasBegun = CountDownLatch(1)
        val mayEnd = CountDownLatch(1)
        val caller = thread(isDaemon = true) {
            DesktopMainThread.runOrWait({
                runs.incrementAndGet()
                hasBegun.countDown()
                mayEnd.await(5, TimeUnit.SECONDS)
            }, 20)
        }
        assertTrue(hasBegun.await(5, TimeUnit.SECONDS))
        caller.join(5_000)
        assertFalse(caller.isAlive, "the caller waits only a little")
        mayEnd.countDown()
        settle()
        settle()
        assertEquals(1, runs.get())
    }

    @Test
    fun `race waits that end just as the work begins run it exactly once`() {
        val rounds = 300
        val runs = List(rounds) { AtomicInteger() }
        val callers = runs.map { count ->
            thread(isDaemon = true) {
                DesktopMainThread.runOrWait({
                    count.incrementAndGet()
                    Thread.yield()
                }, 1)
            }
        }
        callers.forEach { it.join(10_000) }
        settle()
        settle()
        assertEquals(List(rounds) { 1 }, runs.map { it.get() })
    }

    @Test
    fun `work on the main thread runs what it asks for at once, and a mistake does not end the thread`() {
        val order = Collections.synchronizedList(ArrayList<String>())
        DesktopMainThread.call({
            DesktopMainThread.post { order += "later" }
            DesktopMainThread.runOrWait { order += "now" }
            order += "after"
        }, 5_000)
        DesktopMainThread.post { error("a plugin's mistake") }
        settle()
        assertEquals(listOf("now", "after", "later"), order)
    }

    @Test
    fun `a call that is not answered in time is taken back`() {
        val mayEnd = CountDownLatch(1)
        val answered = AtomicInteger()
        DesktopMainThread.post { mayEnd.await(5, TimeUnit.SECONDS) }
        assertFailsWith<TimeoutException> { DesktopMainThread.call({ answered.incrementAndGet() }, 10) }
        mayEnd.countDown()
        settle()
        assertEquals(0, answered.get())
    }
}
