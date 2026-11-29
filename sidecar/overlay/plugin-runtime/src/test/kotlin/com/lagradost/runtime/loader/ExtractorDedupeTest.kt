package com.lagradost.runtime.loader

import com.lagradost.cloudstream3.SubtitleFile
import com.lagradost.cloudstream3.utils.AtomicMutableList
import com.lagradost.cloudstream3.utils.ExtractorApi
import com.lagradost.cloudstream3.utils.ExtractorLink
import com.lagradost.cloudstream3.utils.extractorApis
import org.junit.jupiter.api.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.locks.LockSupport
import kotlin.test.assertEquals
import kotlin.test.assertSame
import kotlin.test.assertTrue

/**
 * [ExtractorDedupe], which the patched `ExtensionLoader` runs after every plugin load. Upstream kept
 * one extractor per name, so voe.sx (and 120 other built-in domains) had no extractor left.
 */
class ExtractorDedupeTest {

    private open class Fake(override val name: String, override val mainUrl: String) : ExtractorApi() {
        override val requiresReferer = false
        override suspend fun getUrl(
            url: String,
            referer: String?,
            subtitleCallback: (SubtitleFile) -> Unit,
            callback: (ExtractorLink) -> Unit,
        ) = Unit
    }

    private class OtherFake(name: String, mainUrl: String) : Fake(name, mainUrl)

    /** The rule `loadExtractor` uses first: the last registered extractor whose address starts the link. */
    private val strip = Regex("""^(https:|)//(www\.|)""")

    private fun matching(list: List<ExtractorApi>, link: String): ExtractorApi? {
        val compare = link.lowercase().replace(strip, "")
        return list.lastOrNull { compare.startsWith(it.mainUrl.replace(strip, "")) }
    }

    @Test
    fun `every built-in extractor address survives`() {
        val builtIn = synchronized(extractorApis) { extractorApis.toList() }
        val copy = builtIn.toMutableList()
        ExtractorDedupe.dropRepeated(copy)
        assertEquals(builtIn.map { it.mainUrl }.toSet(), copy.map { it.mainUrl }.toSet())
        assertTrue(builtIn.groupBy { it.name }.values.any { it.size > 1 }, "the library has shared names")
    }

    @Test
    fun `voe_sx still has its extractor`() {
        val copy = synchronized(extractorApis) { extractorApis.toMutableList() }
        ExtractorDedupe.dropRepeated(copy)
        assertEquals("https://voe.sx", matching(copy, "https://voe.sx/e/kboqccdbjsid")?.mainUrl)
        assertEquals("https://dood.la", matching(copy, "https://dood.la/e/abc")?.mainUrl)
    }

    @Test
    fun `the upstream rule would have lost voe_sx`() {
        // The test above fails when the key is the name alone: proof that it checks the bug.
        val copy = synchronized(extractorApis) { extractorApis.toMutableList() }
        ExtractorDedupe.dropRepeated(copy) { it.name }
        assertTrue(matching(copy, "https://voe.sx/e/kboqccdbjsid")?.mainUrl != "https://voe.sx")
    }

    @Test
    fun `same name on other addresses are all kept in order`() {
        val list = mutableListOf<ExtractorApi>(Fake("Voe", "https://voe.sx"), Fake("Voe", "https://a.com"), Fake("Dood", "https://b.com"))
        val before = list.toList()
        ExtractorDedupe.dropRepeated(list)
        assertEquals(before, list)
    }

    @Test
    fun `a repeated registration keeps the later one in its place`() {
        val first = Fake("Voe", "https://voe.sx")
        val middle = Fake("Dood", "https://dood.la")
        val again = Fake("Voe", "https://voe.sx")
        val list = mutableListOf<ExtractorApi>(first, middle, again)
        ExtractorDedupe.dropRepeated(list)
        assertEquals(2, list.size)
        assertSame(middle, list[0])
        assertSame(again, list[1])
    }

    @Test
    fun `different classes with one name and address are both kept`() {
        val list = mutableListOf<ExtractorApi>(Fake("Upstream", "https://upstream.to"), OtherFake("Upstream", "https://upstream.to"))
        ExtractorDedupe.dropRepeated(list)
        assertEquals(2, list.size)
    }

    @Test
    fun `nothing repeated leaves the list untouched`() {
        var writes = 0
        val list = object : java.util.ArrayList<ExtractorApi>() {
            override fun clear() { writes++; super.clear() }
        }
        list += Fake("A", "https://a.com")
        list += Fake("A", "https://b.com")
        ExtractorDedupe.dropRepeated(list)
        assertEquals(0, writes)
        assertEquals(2, list.size)
    }

    @Test
    fun `concurrent registrations and clean-ups lose nothing`() {
        // Plugins registering while another load cleans up: every distinct extractor must be there
        // exactly once at the end, and no reader may see the list fail.
        repeat(20) { round ->
            val list = AtomicMutableList<ExtractorApi>(mutableListOf())
            val writers = 6
            val perWriter = 200
            val pool = Executors.newFixedThreadPool(writers + 2)
            val start = CountDownLatch(1)
            val stop = AtomicBoolean(false)
            val writersDone = CountDownLatch(writers)
            val readerFailures = AtomicInteger()
            val writerFailures = AtomicInteger()
            repeat(writers) { writer ->
                pool.execute {
                    start.await()
                    try {
                        repeat(perWriter) { index ->
                            // Every extractor twice: the second registration is the repeat to drop.
                            list.add(Fake("Voe", "https://w$writer-$index.example"))
                            list.add(Fake("Voe", "https://w$writer-$index.example"))
                            if (index % 7 == 0) ExtractorDedupe.dropRepeated(list)
                        }
                    } catch (error: Throwable) {
                        writerFailures.incrementAndGet()
                    } finally {
                        writersDone.countDown()
                    }
                }
            }
            repeat(2) {
                pool.execute {
                    start.await()
                    while (!stop.get()) {
                        try {
                            list.withLock { list.lastOrNull { it.mainUrl == "https://w0-0.example" } }
                        } catch (error: Throwable) {
                            readerFailures.incrementAndGet()
                        }
                        // The JVM monitor is not fair: a reader that never lets go starves the writers.
                        LockSupport.parkNanos(20_000)
                    }
                }
            }
            start.countDown()
            assertTrue(writersDone.await(30, TimeUnit.SECONDS), "round $round: writers did not finish")
            stop.set(true)
            pool.shutdown()
            assertTrue(pool.awaitTermination(10, TimeUnit.SECONDS), "round $round: readers did not stop")
            assertEquals(0, writerFailures.get(), "round $round: a registration or clean-up failed")
            ExtractorDedupe.dropRepeated(list)
            val addresses = list.withLock { list.map { it.mainUrl } }
            assertEquals(writers * perWriter, addresses.size, "round $round")
            assertEquals(addresses.size, addresses.toSet().size, "round $round")
            assertEquals(0, readerFailures.get(), "round $round")
        }
    }

    @Test
    fun `clean-up and registration interleaved at the edge keep the newest`() {
        // A plugin re-registers the same extractor while a clean-up runs: whichever order the lock
        // gives, one instance stays and it is the later one.
        repeat(500) {
            val list = AtomicMutableList<ExtractorApi>(mutableListOf(Fake("Voe", "https://voe.sx")))
            val newer = Fake("Voe", "https://voe.sx")
            val ready = CountDownLatch(1)
            val adder = Thread { ready.await(); list.add(newer) }
            val cleaner = Thread { ready.await(); ExtractorDedupe.dropRepeated(list) }
            adder.start(); cleaner.start(); ready.countDown(); adder.join(); cleaner.join()
            ExtractorDedupe.dropRepeated(list)
            assertEquals(1, list.size)
            assertSame(newer, list[0])
        }
    }
}
