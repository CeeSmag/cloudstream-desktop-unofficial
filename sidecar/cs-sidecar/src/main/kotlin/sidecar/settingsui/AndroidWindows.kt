package sidecar.settingsui

import android.content.Context
import android.view.MotionEvent
import android.view.ViewGroup
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntOffset
import com.lagradost.cloudstream3.desktop.shadowui.ShadowDialog

/** What the settings screen shows now. Only the session changes it, on the main thread. */
internal class ScreenState {
    val changes = ViewChanges()
    val trees = PlacedTrees()
    var windows by mutableStateOf(emptyList<ShadowDialog>())
}

/** For Android views inside Compose content, which are drawn again with the same changes. */
internal val LocalViewChanges = staticCompositionLocalOf { ViewChanges() }

/** Every open window over the one below it, as on a phone. Around the windows nothing is drawn. */
@Suppress("DEPRECATION")
@Composable
internal fun AndroidWindows(state: ScreenState, pluginContext: Context) {
    CompositionLocalProvider(
        LocalContext provides pluginContext,
        LocalClipboardManager provides PluginClipboard,
        LocalClipboard provides TextFieldClipboard,
        LocalViewChanges provides state.changes,
        LocalPlacedTrees provides state.trees,
    ) {
        Box(Modifier.fillMaxSize()) {
            state.windows.forEachIndexed { index, open ->
                key(open.id) {
                    val owner = remember { WindowOwner(open) }
                    CompositionLocalProvider(LocalWindowId provides open.id) {
                        AndroidViewTree(owner, state.changes, Modifier.fillMaxSize()) {
                            // The app darkens what is around the windows; here only the windows below are.
                            if (index > 0) drawRect(Color.Black, alpha = open.window.dim, blendMode = BlendMode.SrcAtop)
                        }
                    }
                }
            }
        }
    }
}

/** A dialog's or the activity's window, which finds its own size and place on the screen. */
private class WindowOwner(private val open: ShadowDialog) : ViewTreeOwner {
    override val root: ViewGroup get() = open.window.decorView as ViewGroup
    override var corner = IntOffset.Zero
        private set

    override fun place(constraints: Constraints): TreeSize {
        val width = constraints.maxWidth
        val height = constraints.maxHeight
        var tries = 0
        do {
            val frame = open.window.place(width, height)
            corner = IntOffset(frame.left, frame.top)
            root.viewTreeObserver.dispatchOnGlobalLayout()
            tries++
        } while (root.isLayoutRequested && tries < MOST_PASSES)
        return TreeSize(width, height)
    }

    override fun onTouch(event: MotionEvent): Boolean = open.platform.dispatchTouchEvent(event)

    private companion object {
        /** A listener that changes the views while they are laid out gets another pass, but not without end. */
        const val MOST_PASSES = 3
    }
}
