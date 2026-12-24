package sidecar.settingsui

import android.content.Context
import android.os.DesktopMainThread
import android.util.DisplayMetrics
import android.view.DesktopTicker
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.asComposeCanvas
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.scene.CanvasLayersComposeScene
import androidx.compose.ui.scene.ComposeScene
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi
import org.jetbrains.skia.Color
import org.jetbrains.skia.Surface

/**
 * Lays out and draws the open windows into memory, and passes the viewer's input to them. Everything
 * here runs on the main thread, where the plugin's views and Compose content live.
 */
@OptIn(InternalComposeUiApi::class)
internal class SettingsScreen(pluginContext: Context, size: ScreenSize) : AutoCloseable {
    private val state = ScreenState()
    private val frames = FrameEncoder()
    private val started = System.nanoTime()
    private var surface = Surface.makeRasterN32Premul(size.width, size.height)
    private var drawnVersion = -1
    private val scene: ComposeScene = CanvasLayersComposeScene(
        density = Density(size.density),
        size = IntSize(size.width, size.height),
        coroutineContext = PluginMainDispatcher,
        platformContext = PhonePlatform,
    )

    var size: ScreenSize = size
        private set

    init {
        DisplayMetrics.setDesktop(size.width, size.height, size.density)
        scene.setContent { AndroidWindows(state, pluginContext) }
    }

    fun resize(newSize: ScreenSize) {
        if (newSize == size) return
        size = newSize
        DisplayMetrics.setDesktop(newSize.width, newSize.height, newSize.density)
        surface.close()
        surface = Surface.makeRasterN32Premul(newSize.width, newSize.height)
        scene.size = IntSize(newSize.width, newSize.height)
        frames.forget()
        drawnVersion = -1
    }

    /** Where the page of a web view is seen, if there is one on the topmost window. */
    fun pageView(pages: PluginPages): PageView? =
        state.windows.lastOrNull()?.let { pages.view(state.trees, it.id, size) }

    /** Whether something moves, so that another picture is wanted soon. */
    fun isMoving(): Boolean = DesktopTicker.isActive() || scene.hasInvalidations() || ShadowUi.version.value != drawnVersion

    /** The new picture, or `null` when it would be the same as the last one. */
    fun draw(): EncodedFrame? {
        Snapshot.sendApplyNotifications()
        if (!isMoving()) return null
        state.windows = ShadowUi.dialogs.value
        state.changes.version++
        Snapshot.sendApplyNotifications()
        surface.canvas.clear(Color.TRANSPARENT)
        scene.render(surface.canvas.asComposeCanvas(), System.nanoTime() - started)
        // Views that were laid out for this picture said so too; they are in it already.
        drawnVersion = ShadowUi.version.value
        return frames.encode(surface)
    }

    /** The viewer's mouse is a finger here: it taps, and it scrolls by dragging. */
    fun pointer(type: PointerEventType, x: Float, y: Float) {
        scene.sendPointerEvent(eventType = type, position = Offset(x, y), type = PointerType.Touch)
    }

    fun scroll(x: Float, y: Float, dx: Float, dy: Float) {
        scene.sendPointerEvent(PointerEventType.Scroll, Offset(x, y), Offset(dx, dy))
    }

    /** For Compose content; `false` when nothing there used it. */
    fun key(event: KeyEvent): Boolean = scene.sendKeyEvent(event)

    override fun close() {
        DesktopTicker.stopAll()
        runCatching { scene.close() }.onFailure(DesktopMainThread::log)
        surface.close()
    }
}
