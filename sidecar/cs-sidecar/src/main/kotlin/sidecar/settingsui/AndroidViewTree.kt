package sidecar.settingsui

import android.graphics.Rect
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.onPointerEvent
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import kotlin.math.roundToInt

/** Goes up when Android views may look different, so that Compose lays out and draws them again. */
internal class ViewChanges {
    var version by mutableIntStateOf(0)
}

/** A tree of Android views as [AndroidViewTree] needs it: a window's, or one inside Compose content. */
internal interface ViewTreeOwner {
    val root: ViewGroup

    /** Measures and lays out the views in this much room; answers how much they take. */
    fun place(constraints: Constraints): TreeSize

    /** Where the root's corner is; what is around it belongs to the window too. */
    val corner: IntOffset

    fun onTouch(event: MotionEvent): Boolean
}

internal class TreeSize(val width: Int, val height: Int)

/**
 * Shows a tree of Android views: the views measure, lay out and draw themselves as on Android, and
 * Compose content in them ([AbstractComposeView]) is composed on top, at the place of its view.
 */
@Composable
internal fun AndroidViewTree(
    owner: ViewTreeOwner,
    changes: ViewChanges,
    modifier: Modifier = Modifier,
    drawBelow: DrawScope.() -> Unit = {},
) {
    changes.version
    val composed = composeViewsIn(owner.root)
    val trees = LocalPlacedTrees.current
    val window = LocalWindowId.current
    DisposableEffect(owner) { onDispose { trees.remove(owner) } }
    Layout(
        modifier = modifier.onGloballyPositioned { trees.put(owner, window, it) }.touches(owner).drawBehind {
            changes.version
            drawBelow()
            drawViews(owner)
        },
        content = {
            for (view in composed) {
                key(view) { Layout({ view.Content() }, Modifier.layoutId(view)) { inner, limits -> stacked(inner, limits) } }
            }
        },
    ) { measurables, constraints ->
        changes.version
        val content = composed.zip(measurables).map { (view, measurable) -> HostedContent(view, measurable) }
        val size = owner.place(constraints)
        val placed = content.map { it.finish() }
        layout(size.width, size.height) {
            placed.forEachIndexed { index, placeable -> placeOver(composed[index], placeable, owner.corner) }
        }
    }
}

/** Compose content of a view: as Android's `ComposeView` does it, its parts lie on each other. */
private fun androidx.compose.ui.layout.MeasureScope.stacked(
    inner: List<Measurable>,
    limits: Constraints,
): androidx.compose.ui.layout.MeasureResult {
    val parts = inner.map { it.measure(limits) }
    val width = maxOf(limits.minWidth, parts.maxOfOrNull { it.width } ?: 0)
    val height = maxOf(limits.minHeight, parts.maxOfOrNull { it.height } ?: 0)
    return layout(width, height) { parts.forEach { it.place(0, 0) } }
}

/** Compose may measure content once per layout; Android's groups ask more often and get the same answer. */
private class HostedContent(private val view: AbstractComposeView, private val measurable: Measurable) {
    private var placeable: Placeable? = null

    init {
        view.measurer = { width, height ->
            val measured = placeable ?: measurable.measure(constraintsOf(width, height)).also { placeable = it }
            measured.width.toLong() shl 32 or measured.height.toLong()
        }
        // Compose laid out again because this content changed; the views around it have to hear of it.
        if (view.sizedByContent) view.requestLayout()
    }

    fun finish(): Placeable {
        view.measurer = null
        return placeable ?: measurable.measure(Constraints.fixed(view.width, view.height))
    }

    private fun constraintsOf(width: Int, height: Int): Constraints {
        val (minWidth, maxWidth) = limits(width)
        val (minHeight, maxHeight) = limits(height)
        return Constraints(minWidth, maxWidth, minHeight, maxHeight)
    }

    private fun limits(spec: Int): Pair<Int, Int> {
        val size = View.MeasureSpec.getSize(spec)
        return when (View.MeasureSpec.getMode(spec)) {
            View.MeasureSpec.EXACTLY -> size to size
            View.MeasureSpec.AT_MOST -> 0 to size
            else -> 0 to Constraints.Infinity
        }
    }
}

private fun composeViewsIn(group: ViewGroup): List<AbstractComposeView> = buildList {
    fun visit(view: View) {
        if (view.visibility != View.VISIBLE) return
        if (view is AbstractComposeView && view.hasContent) add(view)
        if (view is ViewGroup) view.children.forEach(::visit)
    }
    visit(group)
}

private fun Placeable.PlacementScope.placeOver(view: View, placeable: Placeable, corner: IntOffset) {
    val at = IntArray(2)
    view.getLocationInWindow(at)
    val seen = Rect()
    if (!view.getGlobalVisibleRect(seen)) return
    val part = SeenPart(seen.left - at[0], seen.top - at[1], seen.right - at[0], seen.bottom - at[1])
    placeable.placeWithLayer(corner.x + at[0], corner.y + at[1]) {
        clip = true
        shape = part
    }
}

/** What a scrolled parent leaves to be seen, and clicked, of the content in it. */
private data class SeenPart(val left: Int, val top: Int, val right: Int, val bottom: Int) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline =
        Outline.Rectangle(androidx.compose.ui.geometry.Rect(left.toFloat(), top.toFloat(), right.toFloat(), bottom.toFloat()))
}

private fun DrawScope.drawViews(owner: ViewTreeOwner) = drawIntoCanvas { canvas ->
    val native = canvas.nativeCanvas
    val saved = native.save()
    native.translate(owner.corner.x.toFloat(), owner.corner.y.toFloat())
    try {
        owner.root.draw(android.graphics.Canvas(SkiaCanvas(native, density, size.width)))
    } catch (mistake: RuntimeException) {
        // A plugin's own view failed to draw; the rest of the screen stays usable.
        android.os.DesktopMainThread.log(mistake)
    }
    native.restoreToCount(saved)
}

/** What no Compose content took goes to the views, as touches and as scrolling. */
@OptIn(ExperimentalComposeUiApi::class)
private fun Modifier.touches(owner: ViewTreeOwner): Modifier = this
    .onPointerEvent(PointerEventType.Press) { touch(owner, it, MotionEvent.ACTION_DOWN) }
    .onPointerEvent(PointerEventType.Move) { if (it.buttonsDown()) touch(owner, it, MotionEvent.ACTION_MOVE) }
    .onPointerEvent(PointerEventType.Release) { touch(owner, it, MotionEvent.ACTION_UP) }
    .onPointerEvent(PointerEventType.Scroll) { scroll(owner, it) }

private fun PointerEvent.buttonsDown(): Boolean = changes.any { it.pressed }

private fun touch(owner: ViewTreeOwner, event: PointerEvent, action: Int) {
    val change = event.changes.firstOrNull() ?: return
    if (change.isConsumed) return
    val x = change.position.x - owner.corner.x
    val y = change.position.y - owner.corner.y
    val time = change.uptimeMillis
    if (owner.onTouch(MotionEvent.obtain(time, time, action, x, y, 0))) change.consume()
}

private const val WHEEL_STEP_DP = 64f

private fun androidx.compose.ui.input.pointer.AwaitPointerEventScope.scroll(owner: ViewTreeOwner, event: PointerEvent) {
    val change = event.changes.firstOrNull() ?: return
    if (change.isConsumed) return
    val step = WHEEL_STEP_DP * density
    val dx = (change.scrollDelta.x * step).roundToInt()
    val dy = (change.scrollDelta.y * step).roundToInt()
    val under = ArrayList<View>()
    owner.root.collectUnder(change.position.x - owner.corner.x, change.position.y - owner.corner.y, under)
    if (under.any { it.onDesktopScrollFirst(dx, dy) } || under.asReversed().any { it.onDesktopScroll(dx, dy) }) change.consume()
}
