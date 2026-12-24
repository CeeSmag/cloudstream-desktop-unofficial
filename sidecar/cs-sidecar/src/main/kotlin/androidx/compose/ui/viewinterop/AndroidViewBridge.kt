@file:JvmName("AndroidView_androidKt")

package androidx.compose.ui.viewinterop

import android.content.Context
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntOffset
import sidecar.settingsui.AndroidViewTree
import sidecar.settingsui.LocalViewChanges
import sidecar.settingsui.TreeSize
import sidecar.settingsui.ViewTreeOwner

/** Desktop bridge for Android's `AndroidView` composable: shows the view the plugin's `factory` makes. */
@Composable
fun <T : View> AndroidView(
    factory: (Context) -> T,
    modifier: Modifier = Modifier,
    update: (T) -> Unit = {},
) = AndroidView(factory, modifier, null, {}, update)

@Composable
fun <T : View> AndroidView(
    factory: (Context) -> T,
    modifier: Modifier = Modifier,
    onReset: ((T) -> Unit)? = null,
    onRelease: (T) -> Unit = {},
    update: (T) -> Unit = {},
) {
    val context = LocalContext.current
    val view = remember(context) { factory(context) }
    val owner = remember(view) { ComposedViewOwner(context, view) }
    SideEffect { update(view) }
    DisposableEffect(view) {
        owner.root.setDesktopAttached(true)
        onDispose {
            owner.root.setDesktopAttached(false)
            onRelease(view)
        }
    }
    AndroidViewTree(owner, LocalViewChanges.current, modifier)
}

/** A view in Compose content: it gets the room Compose gives it. */
private class ComposedViewOwner(context: Context, view: View) : ViewTreeOwner {
    override val root: ViewGroup = FrameLayout(context).apply {
        addView(view, view.layoutParams ?: ViewGroup.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    override val corner: IntOffset get() = IntOffset.Zero

    override fun place(constraints: Constraints): TreeSize {
        root.measure(
            spec(constraints.minWidth, constraints.maxWidth, constraints.hasBoundedWidth),
            spec(constraints.minHeight, constraints.maxHeight, constraints.hasBoundedHeight),
        )
        root.layout(0, 0, root.measuredWidth, root.measuredHeight)
        root.viewTreeObserver.dispatchOnGlobalLayout()
        return TreeSize(
            root.measuredWidth.coerceIn(constraints.minWidth, constraints.maxWidth),
            root.measuredHeight.coerceIn(constraints.minHeight, constraints.maxHeight),
        )
    }

    private fun spec(min: Int, max: Int, bounded: Boolean): Int = when {
        !bounded -> View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
        min == max -> View.MeasureSpec.makeMeasureSpec(max, View.MeasureSpec.EXACTLY)
        else -> View.MeasureSpec.makeMeasureSpec(max, View.MeasureSpec.AT_MOST)
    }

    override fun onTouch(event: MotionEvent): Boolean = root.dispatchTouchEvent(event)
}
