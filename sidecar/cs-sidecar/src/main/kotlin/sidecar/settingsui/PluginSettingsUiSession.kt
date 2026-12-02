package sidecar.settingsui

import android.content.ClipboardManager
import android.content.Context
import android.content.DesktopContextProvider
import android.webkit.WebView
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.pointer.PointerButton
import androidx.compose.ui.input.pointer.PointerButtons
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.unit.Density
import com.lagradost.cloudstream3.desktop.shadowui.ShadowDialog
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi
import com.lagradost.cloudstream3.plugins.Plugin
import com.lagradost.common.storage.DesktopDataStore
import kotlinx.coroutines.asCoroutineDispatcher
import sidecar.PrefStore
import sidecar.SidecarLog
import sidecar.SidecarPrefStore
import java.io.File
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import java.util.function.BiConsumer
import java.util.function.Consumer

/** Result of opening, interacting with, polling, or closing a live plugin settings UI session. */
data class SettingsUiUpdate(
    val sessionId: String,
    /** `"compose"`, `"views"`, or `"none"`. */
    val mode: String,
    val open: Boolean,
    val dirty: Boolean,
    val hasMoreFrames: Boolean,
    val frame: EncodedFrame? = null,
    val toast: String? = null,
    val externalUrl: String? = null,
)

/** One input event sent from the trusted Slint surface into the offscreen Compose scene. */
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
)

/**
 * Manages at most one active offscreen [ImageComposeScene] for `plugin.openSettings(context)`.
 *
 * All Skia/Compose operations execute on one dedicated single-thread daemon executor so concurrent
 * RPC calls (input, poll, resize, close) are serialized cleanly without cross-thread Skia access.
 */
@OptIn(InternalComposeUiApi::class)
class PluginSettingsUiSession(
    private val prefStore: PrefStore = SidecarPrefStore,
    private val storageRootProvider: (String) -> File = { name ->
        File(System.getProperty("cloudstream.data.dir", System.getProperty("java.io.tmpdir")), "plugin_ui_$name")
    },
) {
    private val idCounter = AtomicLong(0L)
    private val executor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "cs-settings-ui").apply { isDaemon = true }
    }
    private val sceneDispatcher = executor.asCoroutineDispatcher()

    private class ActiveSession(
        val id: String,
        val mode: String,
        val pluginContext: Context,
        val clipboard: HostBackedClipboard,
        var scene: ImageComposeScene,
        var width: Int,
        var height: Int,
        var scale: Float,
        val initialPrefs: Map<String, String>,
        var lastVersion: Int,
        var lastToastAt: Long,
        val pendingUrl: AtomicReference<String?> = AtomicReference(null),
        var pointerPressed: Boolean = false,
        val startedNanos: Long = System.nanoTime(),
    )

    private var active: ActiveSession? = null

    fun open(
        plugin: Plugin,
        internalName: String,
        width: Int,
        height: Int,
        scale: Float,
    ): SettingsUiUpdate = onUiThread {
        closeActiveInternal()
        val opener = plugin.openSettings ?: return@onUiThread emptyReply("none")
        val logicalW = FrameEncoder.clampLogical(width, 520)
        val logicalH = FrameEncoder.clampLogical(height, 740)
        val clampedScale = FrameEncoder.clampScale(scale)
        val initialPrefs = HashMap(DesktopDataStore.rawKeyCache)
        val pendingUrl = AtomicReference<String?>(null)
        val clipboard = HostBackedClipboard()

        installSessionHooks(pendingUrl)
        ShadowUi.beginSession(internalName)

        val storageDir = storageRootProvider(internalName).apply { mkdirs() }
        val pluginCtx = DesktopContextProvider.createPluginContext(internalName, storageDir)

        try {
            opener.invoke(pluginCtx)
        } catch (t: Throwable) {
            SidecarLog.info("plugin $internalName openSettings failed: ${t.javaClass.simpleName}: ${t.message}")
            cleanupFailedOpen()
            return@onUiThread emptyReply("none")
        }

        val topDialog = ShadowUi.dialogs.value.lastOrNull()
        if (topDialog == null) {
            cleanupFailedOpen()
            return@onUiThread emptyReply("none")
        }

        val mode = detectMode(topDialog)
        val scene = createScene(logicalW, logicalH, clampedScale, pluginCtx, clipboard)
        val id = "ui-${idCounter.incrementAndGet()}"
        val session = ActiveSession(
            id = id,
            mode = mode,
            pluginContext = pluginCtx,
            clipboard = clipboard,
            scene = scene,
            width = logicalW,
            height = logicalH,
            scale = clampedScale,
            initialPrefs = initialPrefs,
            lastVersion = ShadowUi.version.value,
            lastToastAt = ShadowUi.toast.value?.at ?: 0L,
            pendingUrl = pendingUrl,
        )
        active = session
        renderReply(session, forceRender = true)
    }

    fun input(sessionId: String, input: SettingsUiInput): SettingsUiUpdate = onUiThread {
        val session = active
        if (session == null || session.id != sessionId) {
            return@onUiThread closedReply(sessionId, dirty = false)
        }
        applyInput(session, input)
        if (ShadowUi.dialogs.value.isEmpty()) {
            val toast = takeNewToast(session)
            val externalUrl = session.pendingUrl.getAndSet(null)
            val dirty = closeActiveInternal()
            return@onUiThread closedReply(sessionId, dirty = dirty, toast = toast, externalUrl = externalUrl)
        }
        renderReply(session, forceRender = true)
    }

    fun poll(sessionId: String): SettingsUiUpdate = onUiThread {
        val session = active
        if (session == null || session.id != sessionId) {
            return@onUiThread closedReply(sessionId, dirty = false)
        }
        if (ShadowUi.dialogs.value.isEmpty()) {
            val toast = takeNewToast(session)
            val externalUrl = session.pendingUrl.getAndSet(null)
            val dirty = closeActiveInternal()
            return@onUiThread closedReply(sessionId, dirty = dirty, toast = toast, externalUrl = externalUrl)
        }
        val versionChanged = ShadowUi.version.value != session.lastVersion
        val shouldRender = versionChanged || session.scene.hasInvalidations()
        renderReply(session, forceRender = shouldRender)
    }

    fun close(sessionId: String?): SettingsUiUpdate = onUiThread {
        val session = active
        if (session == null || (sessionId != null && session.id != sessionId)) {
            return@onUiThread closedReply(sessionId.orEmpty(), dirty = false)
        }
        val dirty = closeActiveInternal()
        closedReply(session.id, dirty = dirty)
    }

    fun shutdown() {
        runCatching { onUiThread { closeActiveInternal() } }
        executor.shutdownNow()
    }

    private fun <T> onUiThread(block: () -> T): T =
        executor.submit(Callable(block)).get(15, TimeUnit.SECONDS)

    private fun createScene(
        logicalW: Int,
        logicalH: Int,
        scale: Float,
        pluginCtx: Context,
        clipboard: HostBackedClipboard,
    ): ImageComposeScene = ImageComposeScene(
        width = FrameEncoder.physicalDimension(logicalW, scale),
        height = FrameEncoder.physicalDimension(logicalH, scale),
        density = Density(scale),
        coroutineContext = sceneDispatcher,
        content = { SettingsSceneRoot(pluginCtx, clipboard) },
    )

    private fun applyInput(session: ActiveSession, input: SettingsUiInput) {
        val px = input.x * session.scale
        val py = input.y * session.scale
        when (input.kind) {
            "pointer_down" -> {
                session.pointerPressed = true
                session.scene.sendPointerEvent(
                    eventType = PointerEventType.Press,
                    position = Offset(px, py),
                    buttons = PointerButtons(isPrimaryPressed = true),
                    button = PointerButton.Primary,
                )
            }
            "pointer_move" -> {
                session.scene.sendPointerEvent(
                    eventType = PointerEventType.Move,
                    position = Offset(px, py),
                    buttons = PointerButtons(isPrimaryPressed = session.pointerPressed),
                )
            }
            "pointer_up" -> {
                session.pointerPressed = false
                session.scene.sendPointerEvent(
                    eventType = PointerEventType.Release,
                    position = Offset(px, py),
                    buttons = PointerButtons(isPrimaryPressed = false),
                    button = PointerButton.Primary,
                )
            }
            "scroll" -> {
                session.scene.sendPointerEvent(
                    eventType = PointerEventType.Scroll,
                    position = Offset(px, py),
                    scrollDelta = Offset(input.deltaX, input.deltaY),
                )
            }
            "key_down" -> dispatchKey(session, input, KeyEventType.KeyDown)
            "key_up" -> dispatchKey(session, input, KeyEventType.KeyUp)
            "text" -> dispatchText(session, input.text)
            "paste" -> dispatchPaste(session, input.text)
            "back" -> handleBack(session)
            "resize" -> handleResize(session, input)
        }
    }

    private fun dispatchKey(session: ActiveSession, input: SettingsUiInput, type: KeyEventType) {
        if (type == KeyEventType.KeyDown && input.key == "escape") {
            handleBack(session)
            return
        }
        val mapped = mapKey(input.key)
        val cp = if (input.text.length == 1) input.text[0].code else 0
        if (mapped == Key.Unknown && cp == 0) return
        val event = KeyEvent(
            key = mapped,
            type = type,
            codePoint = cp,
            isCtrlPressed = input.ctrl,
            isMetaPressed = input.meta,
            isAltPressed = input.alt,
            isShiftPressed = input.shift,
        )
        session.scene.sendKeyEvent(event)
    }

    private fun dispatchText(session: ActiveSession, text: String) {
        for (ch in text) {
            if (ch < ' ' && ch != '\n' && ch != '\t') continue
            val key = when (ch) {
                '\n' -> Key.Enter
                '\t' -> Key.Tab
                else -> Key.Unknown
            }
            session.scene.sendKeyEvent(
                KeyEvent(key = key, type = KeyEventType.KeyDown, codePoint = ch.code),
            )
            session.scene.sendKeyEvent(
                KeyEvent(key = key, type = KeyEventType.KeyUp, codePoint = ch.code),
            )
        }
    }

    private fun dispatchPaste(session: ActiveSession, text: String) {
        if (text.isEmpty()) return
        session.clipboard.injectFromHost(text)
        ClipboardManager.setHostInjectedText(text)
        val handled = session.scene.sendKeyEvent(
            KeyEvent(key = Key.V, type = KeyEventType.KeyDown, isCtrlPressed = true),
        )
        session.scene.sendKeyEvent(
            KeyEvent(key = Key.V, type = KeyEventType.KeyUp, isCtrlPressed = true),
        )
        if (!handled) {
            dispatchText(session, text)
        }
    }

    private fun handleBack(session: ActiveSession) {
        val consumed = session.scene.sendKeyEvent(
            KeyEvent(key = Key.Escape, type = KeyEventType.KeyDown),
        )
        session.scene.sendKeyEvent(
            KeyEvent(key = Key.Escape, type = KeyEventType.KeyUp),
        )
        if (!consumed) {
            ShadowUi.dialogs.value.lastOrNull()?.let(::dismissShadowDialog)
        }
    }

    private fun handleResize(session: ActiveSession, input: SettingsUiInput) {
        val logicalW = FrameEncoder.clampLogical(input.width, session.width)
        val logicalH = FrameEncoder.clampLogical(input.height, session.height)
        val clampedScale = FrameEncoder.clampScale(input.scale)
        if (logicalW == session.width && logicalH == session.height && clampedScale == session.scale) {
            return
        }
        session.scene.close()
        session.width = logicalW
        session.height = logicalH
        session.scale = clampedScale
        session.scene = createScene(logicalW, logicalH, clampedScale, session.pluginContext, session.clipboard)
    }

    private fun renderReply(session: ActiveSession, forceRender: Boolean): SettingsUiUpdate {
        val frame = if (forceRender) {
            val nano = (System.nanoTime() - session.startedNanos).coerceAtLeast(0L)
            val image = session.scene.render(nano)
            try {
                FrameEncoder.encode(image)
            } finally {
                image.close()
            }
        } else {
            null
        }
        session.lastVersion = ShadowUi.version.value
        val toastText = takeNewToast(session)
        val externalUrl = session.pendingUrl.getAndSet(null)
        val stillOpen = ShadowUi.dialogs.value.isNotEmpty()
        if (!stillOpen) {
            val dirty = closeActiveInternal()
            return SettingsUiUpdate(
                sessionId = session.id,
                mode = session.mode,
                open = false,
                dirty = dirty,
                hasMoreFrames = false,
                frame = frame,
                toast = toastText,
                externalUrl = externalUrl,
            )
        }
        return SettingsUiUpdate(
            sessionId = session.id,
            mode = session.mode,
            open = true,
            dirty = hasPrefChanges(session.initialPrefs),
            hasMoreFrames = session.scene.hasInvalidations(),
            frame = frame,
            toast = toastText,
            externalUrl = externalUrl,
        )
    }

    private fun closeActiveInternal(): Boolean {
        val session = active ?: return false
        active = null
        clearSessionHooks()
        session.clipboard.clear()
        ClipboardManager.setHostInjectedText(null)
        for (dialog in ShadowUi.dialogs.value.reversed()) {
            runCatching { dismissShadowDialog(dialog) }
        }
        runCatching { session.scene.close() }
        ShadowUi.endSession()
        return flushChangedPrefs(session.initialPrefs)
    }

    private fun cleanupFailedOpen() {
        clearSessionHooks()
        ClipboardManager.setHostInjectedText(null)
        ShadowUi.endSession()
    }

    private fun installSessionHooks(pendingUrl: AtomicReference<String?>) {
        Context.externalUrlHandler = Consumer { url ->
            if (!url.isNullOrBlank()) pendingUrl.set(url)
        }
        WebView.loadUrlHandler = BiConsumer { _, url ->
            if (!url.isNullOrBlank() && (url.startsWith("http://") || url.startsWith("https://"))) {
                pendingUrl.set(url)
            }
        }
    }

    private fun clearSessionHooks() {
        Context.externalUrlHandler = null
        WebView.loadUrlHandler = null
    }

    private fun hasPrefChanges(initial: Map<String, String>): Boolean {
        val current = DesktopDataStore.rawKeyCache
        if (current.size != initial.size) return true
        for ((k, v) in current) {
            if (initial[k] != v) return true
        }
        return false
    }

    /**
     * Synchronously writes any preference mutations to SQLDelight before the host reloads or
     * parks this sidecar worker.
     */
    private fun flushChangedPrefs(initial: Map<String, String>): Boolean {
        var dirty = false
        val current = HashMap(DesktopDataStore.rawKeyCache)
        for ((key, value) in current) {
            if (initial[key] != value) {
                runCatching { prefStore.write(key, value) }
                dirty = true
            }
        }
        for (key in initial.keys) {
            if (key !in current) {
                runCatching { prefStore.remove(key) }
                dirty = true
            }
        }
        return dirty
    }

    private fun detectMode(dialog: ShadowDialog): String {
        val contentView = when (val p = dialog.platform) {
            is android.app.Dialog -> p.contentView ?: dialog.view
            else -> dialog.view
        }
        return if (findRootComposeView(contentView) != null) "compose" else "views"
    }

    private fun emptyReply(mode: String) = SettingsUiUpdate(
        sessionId = "",
        mode = mode,
        open = false,
        dirty = false,
        hasMoreFrames = false,
    )

    private fun takeNewToast(session: ActiveSession): String? {
        val toastEvent = ShadowUi.toast.value ?: return null
        if (toastEvent.at <= session.lastToastAt) return null
        session.lastToastAt = toastEvent.at
        return toastEvent.text
    }

    private fun closedReply(
        sessionId: String,
        dirty: Boolean,
        toast: String? = null,
        externalUrl: String? = null,
    ) = SettingsUiUpdate(
        sessionId = sessionId,
        mode = "none",
        open = false,
        dirty = dirty,
        hasMoreFrames = false,
        toast = toast,
        externalUrl = externalUrl,
    )

    private fun mapKey(name: String): Key = when (name.lowercase()) {
        "backspace" -> Key.Backspace
        "delete" -> Key.Delete
        "enter", "return" -> Key.Enter
        "tab" -> Key.Tab
        "escape" -> Key.Escape
        "left", "arrowleft" -> Key.DirectionLeft
        "right", "arrowright" -> Key.DirectionRight
        "up", "arrowup" -> Key.DirectionUp
        "down", "arrowdown" -> Key.DirectionDown
        "home" -> Key.MoveHome
        "end" -> Key.MoveEnd
        "pageup" -> Key.PageUp
        "pagedown" -> Key.PageDown
        "space" -> Key.Spacebar
        "a" -> Key.A
        "c" -> Key.C
        "v" -> Key.V
        "x" -> Key.X
        "z" -> Key.Z
        else -> Key.Unknown
    }
}
