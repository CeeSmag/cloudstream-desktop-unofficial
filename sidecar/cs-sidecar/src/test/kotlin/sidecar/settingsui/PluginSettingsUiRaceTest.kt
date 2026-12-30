package sidecar.settingsui

import android.app.Dialog
import android.content.Context
import android.os.DesktopMainThread
import android.view.View
import android.widget.FrameLayout
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi
import com.lagradost.common.storage.DesktopDataStore
import org.junit.jupiter.api.Test
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Race tests (RULES.md section 9) of the settings screen: the app's calls come from several threads. */
class PluginSettingsUiRaceTest {
    private fun together(threads: Int, work: (Int) -> Unit) {
        val start = CountDownLatch(1)
        val done = CountDownLatch(threads)
        val failure = AtomicReference<Throwable?>(null)
        repeat(threads) { number ->
            thread(isDaemon = true) {
                try {
                    start.await(5, TimeUnit.SECONDS)
                    work(number)
                } catch (mistake: Throwable) {
                    failure.compareAndSet(null, mistake)
                } finally {
                    done.countDown()
                }
            }
        }
        start.countDown()
        assertTrue(done.await(40, TimeUnit.SECONDS), "every caller is answered")
        assertNull(failure.get(), "a caller got an error: ${failure.get()}")
    }

    private fun composeWindow(context: Context) {
        val view = ComposeView(context)
        view.setContent { Box(Modifier.fillMaxSize().background(Color(0xFF1A1E2E))) }
        Dialog(context).apply { setContentView(view, FrameLayout.LayoutParams(240, 200)); show() }
    }

    @Test
    fun raceInputsPollsResizesAndCloseNeverFailOrHang() {
        val session = PluginSettingsUiSession(prefStore = MemoryPrefStore())
        try {
            val id = session.open(pluginWith(::composeWindow), "ExampleTube", 240, 200, 1f).sessionId
            together(8) { caller ->
                repeat(40) { round ->
                    when ((caller + round) % 5) {
                        0 -> session.input(id, SettingsUiInput(kind = "pointer_move", x = 50f, y = 50f))
                        1 -> session.poll(id)
                        2 -> session.input(id, SettingsUiInput(kind = "resize", width = 200 + round % 3 * 20, height = 180))
                        3 -> if (caller == 0 && round >= 28) session.close(id) else session.input("old", SettingsUiInput(kind = "back"))
                        else -> assertFalse(session.poll("old").open)
                    }
                }
            }
            assertFalse(session.poll(id).open)
            assertFalse(session.close(id).open)
        } finally {
            session.shutdown()
        }
    }

    /** What a plugin says once must reach the app once, whichever call it is that carries it. */
    @Test
    fun raceManyCallersEachMessageOfThePluginArrivesExactlyOnce() {
        val said = 40
        val clicks = AtomicInteger()
        val settings = OpenSettings({ context ->
            val view = View(context).apply { setOnClickListener { context.openAddress(clicks.incrementAndGet()) } }
            Dialog(context).apply { setContentView(view, FrameLayout.LayoutParams(400, 320)); show() }
        })
        val heard = Collections.synchronizedList(ArrayList<String>())
        settings.use {
            val id = settings.last.sessionId
            val isOver = AtomicReference(false)
            val listeners = List(4) {
                thread(isDaemon = true) { while (!isOver.get()) settings.session.poll(id).externalUrl?.let(heard::add) }
            }
            repeat(said) { number ->
                settings.session.input(id, SettingsUiInput(kind = "pointer_down", x = 200f, y = 160f)).externalUrl?.let(heard::add)
                settings.session.input(id, SettingsUiInput(kind = "pointer_up", x = 200f, y = 160f)).externalUrl?.let(heard::add)
                val until = System.nanoTime() + 2_000_000_000L
                while (heard.size <= number && System.nanoTime() < until) Thread.sleep(1)
            }
            isOver.set(true)
            listeners.forEach { it.join(5_000) }
        }
        assertEquals(List(said) { "https://example.test/${it + 1}" }, heard.toList())
    }

    private fun Context.openAddress(number: Int) =
        startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("https://example.test/$number")))

    /** The second opening gets to the main thread before the first one: the first must not start any more. */
    @Test
    fun raceAnOpeningThatIsOvertakenNeverStarts() {
        val isOvertaken = CountDownLatch(1)
        val openings = AtomicInteger()
        val session = PluginSettingsUiSession(prefStore = MemoryPrefStore(), postOpening = { opening ->
            if (openings.getAndIncrement() == 0) isOvertaken.await(5, TimeUnit.SECONDS)
            DesktopMainThread.post(opening)
        })
        val shown = Collections.synchronizedList(ArrayList<String>())
        fun open(name: String) = session.open(pluginWith { shown += name; composeWindow(it) }, name, 240, 200, 1f)
        try {
            val first = thread(isDaemon = true) { open("ExampleTube") }
            while (openings.get() == 0) Thread.sleep(1)
            val second = open("SampleCine")
            isOvertaken.countDown()
            first.join(5_000)
            assertEquals(listOf("SampleCine"), shown.toList())
            assertTrue(session.poll(second.sessionId).open)
            assertEquals(1, ShadowUi.dialogs.value.size)
        } finally {
            session.shutdown()
        }
    }

    /** One is on the screen and three more are opened; whichever way these reach the main thread, the last one is left. */
    @Test
    fun raceOpeningsInAnyOrderLeaveTheNewestOnTheScreen() =
        listOf("123", "132", "213", "231", "312", "321").forEach(::openingsArriveAs)

    private fun openingsArriveAs(order: String) {
        val gates = List(4) { CountDownLatch(1) }.onEachIndexed { number, gate -> if (number == 0) gate.countDown() }
        val opened = AtomicInteger()
        val posted = AtomicInteger()
        val store = MemoryPrefStore()
        val shown = Collections.synchronizedList(ArrayList<String>())
        val session = PluginSettingsUiSession(prefStore = store, postOpening = { opening ->
            gates[opened.getAndIncrement()].await(5, TimeUnit.SECONDS)
            DesktopMainThread.post(opening)
            posted.incrementAndGet()
        })
        fun open(number: Int): String {
            val key = "ExampleTube_${order}_$number"
            val plugin = pluginWith { shown += key; DesktopDataStore.rawKeyCache[key] = "1"; composeWindow(it) }
            return session.open(plugin, "ExampleTube", 240, 200, 1f).sessionId
        }
        fun reach(counter: AtomicInteger, count: Int) {
            val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (counter.get() < count && System.nanoTime() < until) Thread.sleep(1)
            assertEquals(count, counter.get(), "order $order")
        }
        try {
            open(0)
            val newest = AtomicReference("")
            val callers = (1..3).map { number ->
                thread(isDaemon = true) { open(number).let { if (number == 3) newest.set(it) } }.also { reach(opened, number + 1) }
            }
            order.forEachIndexed { at, number -> gates[number.digitToInt()].countDown(); reach(posted, at + 2) }
            callers.forEach { it.join(5_000) }
            assertTrue(session.poll(newest.get()).open, "the newest is open, order $order")
            assertEquals(1, ShadowUi.dialogs.value.size, "windows left, order $order")
            session.close(newest.get())
            assertEquals(shown.sorted(), store.writes.keys.sorted(), "saved, order $order")
        } finally {
            session.shutdown()
            shown.forEach(DesktopDataStore.rawKeyCache::remove)
        }
    }

    /** Settings opened at the same moment: one is left, and each of the others that was shown is saved. */
    @Test
    fun raceOpeningsLeaveOneOpenAndSaveTheOthers() = repeat(15) { round ->
        val store = MemoryPrefStore()
        val session = PluginSettingsUiSession(prefStore = store)
        val shown = Collections.synchronizedList(ArrayList<String>())
        val ids = Collections.synchronizedList(ArrayList<String>())
        try {
            together(6) { caller ->
                val key = "ExampleTube_${round}_$caller"
                val plugin = pluginWith { context ->
                    shown += key
                    DesktopDataStore.rawKeyCache[key] = "1"
                    composeWindow(context)
                }
                ids += session.open(plugin, "ExampleTube", 240, 200, 1f).sessionId
            }
            val open = ids.filter { session.poll(it).open }
            assertEquals(1, open.size, "open: $open")
            assertEquals(1, ShadowUi.dialogs.value.size, "windows left")
            assertFalse(session.close(open.single()).open)
            assertEquals(shown.sorted(), store.writes.keys.sorted(), "saved")
        } finally {
            session.shutdown()
            shown.forEach(DesktopDataStore.rawKeyCache::remove)
        }
    }
}
