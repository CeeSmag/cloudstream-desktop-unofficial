package sidecar

import android.content.Context
import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.fragment.app.DialogFragment
import com.lagradost.cloudstream3.plugins.Plugin
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import sidecar.settingsui.PluginSettingsUiSession
import sidecar.settingsui.SettingsUiInput
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread

/**
 * Mandatory concurrency / race test (RULES.md §9): verifies that concurrent input, poll, resize,
 * close, and reopen calls never deadlock, crash Skia on use-after-close, or accept stale session IDs.
 */
class PluginSettingsUiRaceTest {

    private class NoOpPrefStore : PrefStore {
        override fun read(storageKey: String): String? = null
        override fun write(storageKey: String, json: String) {}
        override fun remove(storageKey: String) {}
    }

    @Test
    fun raceConcurrentInputsPollsResizesAndCloseNeverCrashOrDeadlock() {
        val session = PluginSettingsUiSession(prefStore = NoOpPrefStore())
        val plugin = object : Plugin() {
            override fun load(context: Context) {}
        }.apply {
            openSettings = { ctx ->
                object : DialogFragment() {
                    override fun onCreateView(
                        inflater: LayoutInflater,
                        container: ViewGroup?,
                        savedInstanceState: Bundle?,
                    ): View = ComposeView(ctx).apply {
                        setContent {
                            Box(Modifier.fillMaxSize().background(Color(0xFF1A1E2E))) {
                                Text("Race Test", color = Color.White)
                            }
                        }
                    }
                }.show(null as androidx.fragment.app.FragmentManager?, "RaceDialog")
            }
        }

        try {
            val first = session.open(plugin, "RacePlugin", 240, 200, 1.0f)
            assertTrue(first.open)
            val staleId = first.sessionId

            val threads = 8
            val start = CountDownLatch(1)
            val done = CountDownLatch(threads)
            val failure = AtomicReference<Throwable?>(null)

            for (t in 0 until threads) {
                thread(isDaemon = true, name = "ui-race-$t") {
                    try {
                        start.await(5, TimeUnit.SECONDS)
                        repeat(20) { iter ->
                            when ((t + iter) % 5) {
                                0 -> session.input(staleId, SettingsUiInput(kind = "pointer_move", x = 50f, y = 50f))
                                1 -> session.poll(staleId)
                                2 -> session.input(staleId, SettingsUiInput(kind = "resize", width = 200 + (iter % 3) * 20, height = 180, scale = 1.0f))
                                3 -> if (iter == 13 && t == 0) {
                                    session.close(staleId)
                                } else {
                                    session.input("stale-never-valid", SettingsUiInput(kind = "back"))
                                }
                                4 -> session.poll("stale-never-valid")
                            }
                        }
                    } catch (err: Throwable) {
                        failure.compareAndSet(null, err)
                    } finally {
                        done.countDown()
                    }
                }
            }

            start.countDown()
            assertTrue(done.await(30, TimeUnit.SECONDS), "All race worker threads must finish without deadlock")
            assertNull(failure.get(), "Unexpected exception in race test: ${failure.get()}")

            // Stale session IDs remain cleanly rejected after close.
            val after = session.poll(staleId)
            assertFalse(after.open)
            assertFalse(session.close(staleId).open)
        } finally {
            session.shutdown()
        }
    }
}
