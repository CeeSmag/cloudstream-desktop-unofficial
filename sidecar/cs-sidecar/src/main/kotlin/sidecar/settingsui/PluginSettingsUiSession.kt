package sidecar.settingsui

import android.content.ClipboardManager
import android.content.Context
import android.content.DesktopContextProvider
import android.graphics.DesktopGraphics
import android.os.DesktopMainThread
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.platform.AbstractComposeView
import com.fasterxml.jackson.databind.JsonNode
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi
import com.lagradost.cloudstream3.plugins.Plugin
import sidecar.PrefStore
import sidecar.SidecarLog
import sidecar.SidecarPrefStore
import java.io.File
import java.util.UUID
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicReference
import java.util.function.BiConsumer
import java.util.function.Consumer

/** Result of opening, interacting with, polling, or closing a live plugin settings UI session. */
data class SettingsUiUpdate(
    val sessionId: String,
    /** `"waiting"` until the plugin shows something, then `"compose"` or `"views"`; `"none"` when it shows nothing. */
    val mode: String,
    val open: Boolean,
    val dirty: Boolean = false,
    /** Whether another picture is wanted soon. */
    val hasMoreFrames: Boolean = false,
    /** The size of the whole screen, and how many of its pixels make one of the app's window. */
    val screenWidth: Int = 0,
    val screenHeight: Int = 0,
    val scale: Float = 1f,
    /** How dark everything around the windows is, 0 to 1. */
    val backdrop: Float = 0f,
    val frame: EncodedFrame? = null,
    val toast: String? = null,
    val externalUrl: String? = null,
    /** Text the plugin copied, for the viewer's clipboard. */
    val copied: String? = null,
    /** After a click the plugin looked for text on the clipboard, which only the viewer can hand over. */
    val wantsClipboard: Boolean = false,
    /** The plugin asked for the app to start again; the host reloads the plugin. */
    val restart: Boolean = false,
    /** What the browser of the plugin's web views is to do, in order (`core_model::PageCommand`). */
    val pages: List<Map<String, Any?>> = emptyList(),
    /** Where the page to be seen is. */
    val pageView: PageView? = null,
)

/** One input event sent from the trusted Slint surface into the plugin's screen. */
data class SettingsUiInput(
    val kind: String,
    val x: Float = 0f,
    val y: Float = 0f,
    val deltaX: Float = 0f,
    val deltaY: Float = 0f,
    val key: String = "",
    val text: String = "",
    val ctrl: Boolean = false,
    val shift: Boolean = false,
    val alt: Boolean = false,
    val meta: Boolean = false,
    val width: Int = 0,
    val height: Int = 0,
    val scale: Float = 1f,
    /** What happened in the browser of the plugin's web views (`core_model::PageEvent`). */
    val events: JsonNode? = null,
)

/**
 * Shows at most one plugin's own settings (`plugin.openSettings(context)`) at a time.
 *
 * The plugin's code, its views and the drawing all run on [DesktopMainThread], as on Android. Calls
 * from the app come on other threads and wait only a moment: a plugin that keeps the main thread busy
 * makes the picture late, not the app.
 */
class PluginSettingsUiSession(
    private val prefStore: PrefStore = SidecarPrefStore,
    /** How long a plugin may take to show its first window, e.g. because it loads something before. */
    private val firstWindowMillis: Long = 8_000L,
    /** How the opening gets to the main thread; tests hold it up there. */
    private val postOpening: (Runnable) -> Unit = { DesktopMainThread.post(it) },
    private val storageRootProvider: (String) -> File = { name ->
        File(System.getProperty("cloudstream.data.dir", System.getProperty("java.io.tmpdir")), "plugin_ui_$name")
    },
) {
    /** The one that is open. Read by any thread, changed only on the main thread or by [open]. */
    private val active = AtomicReference<Session?>(null)

    /**
     * The one whose windows, handlers and settings are in use. Main thread only. Not always [active]: openings
     * can reach the main thread in another order than they were made.
     */
    private var onScreen: Session? = null

    /** [showsPages]: the app has a browser for the pages of web views. */
    fun open(
        plugin: Plugin,
        internalName: String,
        width: Int,
        height: Int,
        scale: Float,
        showsPages: Boolean = false,
    ): SettingsUiUpdate {
        val opener = plugin.openSettings ?: return SettingsUiUpdate("", "none", open = false)
        val pages = if (showsPages) PluginPages(onMissing = ::openOutside) else null
        val session = Session("ui-${UUID.randomUUID()}", internalName, ScreenSize.fitting(width, height, scale), pages)
        active.set(session)
        postOpening {
            onScreen?.takeIf { it !== active.get() }?.end()
            session.start(opener)
        }
        return firstPicture(session)
    }

    /** Most plugins show their window at once; the answer is then already the finished picture. */
    private fun firstPicture(session: Session): SettingsUiUpdate {
        val until = System.nanoTime() + OPEN_WAIT_MILLIS * NANOS_PER_MILLI
        while (true) {
            val left = (until - System.nanoTime()) / NANOS_PER_MILLI
            val update = session.update(maxOf(left, 1L))
            if (update.mode != "waiting" || left <= 0) return update
            Thread.sleep(FIRST_LOOK_MILLIS)
        }
    }

    fun input(sessionId: String, input: SettingsUiInput): SettingsUiUpdate {
        val session = sessionOf(sessionId) ?: return closedReply(sessionId)
        // Posted on its own, so that it is not lost when the main thread is busy for a while.
        DesktopMainThread.post { session.apply(input) }
        return session.update(STEP_WAIT_MILLIS)
    }

    fun poll(sessionId: String): SettingsUiUpdate =
        sessionOf(sessionId)?.update(STEP_WAIT_MILLIS) ?: closedReply(sessionId)

    fun close(sessionId: String?): SettingsUiUpdate {
        val session = active.get()?.takeIf { sessionId == null || it.id == sessionId } ?: return closedReply(sessionId.orEmpty())
        return try {
            DesktopMainThread.call({ session.finish() }, CLOSE_WAIT_MILLIS)
        } catch (_: TimeoutException) {
            // The plugin keeps the main thread busy; it is closed as soon as that is over.
            DesktopMainThread.post { session.finish() }
            SettingsUiUpdate(session.id, "none", open = false, dirty = true)
        }
    }

    fun shutdown() {
        runCatching { close(null) }
    }

    /** Without a browser for them, the page a plugin wants to show is offered to the viewer's own. */
    private fun openOutside(addresses: List<String>) {
        addresses.lastOrNull { WEB_ADDRESS.containsMatchIn(it) }?.let { active.get()?.offer(it) }
    }

    private fun sessionOf(id: String): Session? = active.get()?.takeIf { it.id == id }

    private fun closedReply(sessionId: String) = SettingsUiUpdate(sessionId, "none", open = false)

    /** One opened settings screen. Except for [update], everything here runs on the main thread. */
    private inner class Session(
        val id: String,
        private val plugin: String,
        private var size: ScreenSize,
        private val pages: PluginPages?,
    ) {

        /** When a window was last seen; before the first one, when the settings were opened. */
        private var lastWindow = System.nanoTime()

        /** What was seen and not fetched yet: a caller may have stopped waiting for it. */
        private val seen = ConcurrentLinkedQueue<SettingsUiUpdate>()
        private val url = AtomicReference<String?>(null)
        private val copied = AtomicReference<String?>(null)
        private var prefs: PrefChanges? = null
        private var screen: SettingsScreen? = null
        private var keys: SettingsKeys? = null
        private var lastToastAt = 0L
        private var lastClick: Click? = null
        private var wantsClipboard = false
        private var failed = false
        private var shown = false
        private var ended = false

        fun start(opener: (Context) -> Unit) {
            // One that was opened right after this one, or a close, may have been quicker. Starting now
            // would take the screen from the newest.
            if (active.get() !== this) {
                ended = true
                return
            }
            onScreen = this
            try {
                begin(opener)
            } catch (mistake: Throwable) {
                SidecarLog.info("plugin $plugin openSettings failed: ${mistake.javaClass.simpleName}: ${mistake.message}")
                DesktopMainThread.log(mistake)
                failed = true
            }
        }

        private fun begin(opener: (Context) -> Unit) {
            prefs = PrefChanges(prefStore)
            DrawingLibrary.prepare()
            DesktopGraphics.install(SkiaText, SkiaBitmaps::decode)
            ClipboardManager.setHostInjectedText(null)
            ClipboardManager.copyListener = Consumer { text -> copied.set(text) }
            ClipboardManager.wantedListener = Runnable { DesktopMainThread.post(::clipboardWanted) }
            Context.externalUrlHandler = Consumer { address -> if (!address.isNullOrBlank()) url.set(address) }
            WebView.loadUrlHandler = BiConsumer { _, address -> if (address != null && WEB_ADDRESS.containsMatchIn(address)) offer(address) }
            pages?.open()
            ShadowUi.beginSession(plugin)
            val context = DesktopContextProvider.createPluginContext(plugin, storageRootProvider(plugin).apply { mkdirs() })
            screen = SettingsScreen(context, size).also { keys = SettingsKeys(it) }
            opener(context)
        }

        /** The app asks the viewer whether to open this address in their browser. */
        fun offer(address: String) = url.set(address)

        fun apply(input: SettingsUiInput) {
            val screen = screen ?: return
            val keys = keys ?: return
            val x = input.x * size.scale
            val y = input.y * size.scale
            when (input.kind) {
                "pointer_down" -> {
                    ShadowUi.touchMode = true
                    screen.pointer(PointerEventType.Press, x, y)
                }
                "pointer_move" -> screen.pointer(PointerEventType.Move, x, y)
                "pointer_up" -> {
                    screen.pointer(PointerEventType.Release, x, y)
                    lastClick = Click(x, y, System.nanoTime())
                }
                "scroll" -> screen.scroll(x, y, input.deltaX, input.deltaY)
                "key_down" -> keys.key(input, down = true)
                "key_up" -> keys.key(input, down = false)
                "text" -> keys.text(input.text)
                "paste" -> keys.paste(input.text)
                "clipboard" -> clickAgainWith(input.text)
                "back" -> keys.back()
                "pages" -> input.events?.let { pages?.apply(it) }
                "resize" -> {
                    size = size.resizedTo(input.width, input.height)
                    screen.resize(size)
                }
            }
        }

        private fun clipboardWanted() {
            val clicked = lastClick ?: return
            wantsClipboard = System.nanoTime() - clicked.at < CLICK_MILLIS * NANOS_PER_MILLI
        }

        /** The viewer hands over their clipboard's text: the button that looked for it is pressed again. */
        private fun clickAgainWith(text: String) {
            val screen = screen ?: return
            val clicked = lastClick ?: return
            ClipboardManager.setHostInjectedText(text)
            screen.pointer(PointerEventType.Press, clicked.x, clicked.y)
            screen.pointer(PointerEventType.Release, clicked.x, clicked.y)
        }

        /** What is new, waiting for it at most [waitMillis]. Any thread but the main one. */
        fun update(waitMillis: Long): SettingsUiUpdate {
            seen.poll()?.let { return it }
            try {
                // One that was given up while it drew has ended by now; what it saw is fetched first.
                DesktopMainThread.call({ if (seen.isEmpty()) seen.add(look()) }, waitMillis)
            } catch (_: TimeoutException) {
                // The plugin keeps the main thread busy.
            }
            return seen.poll() ?: waiting()
        }

        private fun look(): SettingsUiUpdate {
            if (ended) return closedReply(id)
            val windows = ShadowUi.dialogs.value
            if (ShadowUi.restartRequested.value) return finish()
            if (windows.isNotEmpty()) {
                shown = true
                lastWindow = System.nanoTime()
                return picture(windows.map { it.window.dim })
            }
            val waited = (System.nanoTime() - lastWindow) / NANOS_PER_MILLI
            val limit = when {
                shown -> NEXT_WINDOW_MILLIS
                failed || ShadowUi.toast.value != null -> 0L
                else -> firstWindowMillis
            }
            return if (waited >= limit) finish() else waiting()
        }

        private fun waiting() = SettingsUiUpdate(id, "waiting", open = true, hasMoreFrames = true)

        private fun picture(dims: List<Float>): SettingsUiUpdate {
            val screen = checkNotNull(screen)
            val frame = screen.draw()
            return SettingsUiUpdate(
                sessionId = id,
                mode = if (ShadowUi.dialogs.value.any { hasCompose(it.window.decorView) }) "compose" else "views",
                open = true,
                dirty = prefs?.any() == true,
                hasMoreFrames = screen.isMoving(),
                screenWidth = size.width,
                screenHeight = size.height,
                scale = size.scale,
                backdrop = 1f - dims.fold(1f) { light, dim -> light * (1f - dim) },
                frame = frame,
                toast = newToast(),
                externalUrl = url.getAndSet(null),
                copied = copied.getAndSet(null),
                wantsClipboard = wantsClipboard.also { wantsClipboard = false },
                pages = pages?.takeCommands().orEmpty(),
                pageView = pages?.let(screen::pageView),
            )
        }

        private fun newToast(): String? {
            val toast = ShadowUi.toast.value?.takeIf { it.at > lastToastAt } ?: return null
            lastToastAt = toast.at
            return toast.text
        }

        /** Closes what is open and says what the plugin still wanted to say. */
        fun finish(): SettingsUiUpdate {
            if (ended) return closedReply(id)
            val restart = ShadowUi.restartRequested.value
            val dirty = end()
            return SettingsUiUpdate(
                id, "none", open = false, dirty = dirty, toast = newToast(), externalUrl = url.getAndSet(null),
                copied = copied.getAndSet(null), restart = restart, pages = pages?.takeCommands().orEmpty(),
            )
        }

        fun end(): Boolean {
            if (ended) return false
            ended = true
            active.compareAndSet(this, null)
            // What follows belongs to the one on the screen; this one never got there.
            if (onScreen !== this) return false
            onScreen = null
            runCatching { ShadowUi.closeAll() }.onFailure(DesktopMainThread::log)
            runCatching { screen?.close() }.onFailure(DesktopMainThread::log)
            screen = null
            keys = null
            BackHandlers.clear()
            ShadowUi.endSession()
            Context.externalUrlHandler = null
            WebView.loadUrlHandler = null
            pages?.close()
            ClipboardManager.copyListener = null
            ClipboardManager.wantedListener = null
            ClipboardManager.setHostInjectedText(null)
            return prefs?.write() == true
        }
    }

    /** Where and when the viewer last clicked. */
    private class Click(val x: Float, val y: Float, val at: Long)

    private companion object {
        /** A plugin that looks at the clipboard later than this after a click does it on its own. */
        const val CLICK_MILLIS = 1_500L
        const val OPEN_WAIT_MILLIS = 1_500L

        /** Plugins close one window and then open the next one, which may take them a moment. */
        const val NEXT_WINDOW_MILLIS = 1_000L
        const val FIRST_LOOK_MILLIS = 10L
        const val STEP_WAIT_MILLIS = 400L
        const val CLOSE_WAIT_MILLIS = 5_000L
        const val NANOS_PER_MILLI = 1_000_000L
        val WEB_ADDRESS = Regex("^https?://")

        fun hasCompose(view: View): Boolean =
            view is AbstractComposeView || view is ViewGroup && view.children.any(::hasCompose)
    }
}
