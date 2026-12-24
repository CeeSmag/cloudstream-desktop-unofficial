package sidecar.settingsui

import android.graphics.Rect
import android.view.View
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.positionInWindow
import kotlin.math.roundToInt

/**
 * Where each tree of Android views is on the screen: the browser shows web pages over the picture
 * and has to know the place of their views. Belongs to the main thread.
 */
internal class PlacedTrees {
    private class Tree(val owner: ViewTreeOwner, val window: Long, val coordinates: LayoutCoordinates)

    private val trees = HashMap<View, Tree>()

    fun put(owner: ViewTreeOwner, window: Long, coordinates: LayoutCoordinates) {
        trees[owner.root] = Tree(owner, window, coordinates)
    }

    fun remove(owner: ViewTreeOwner) {
        trees.remove(owner.root)
    }

    /** The part of [view] that is to be seen in [window]; `null` when it is somewhere else or hidden. */
    fun seen(view: View, window: Long): Rect? {
        val tree = trees[view.rootView]?.takeIf { it.window == window && it.coordinates.isAttached } ?: return null
        val part = Rect()
        if (!view.isAttachedToWindow || !view.getGlobalVisibleRect(part)) return null
        val at = tree.coordinates.positionInWindow()
        part.offset(at.x.roundToInt() + tree.owner.corner.x, at.y.roundToInt() + tree.owner.corner.y)
        val room = tree.coordinates.boundsInWindow()
        val isSeen = part.intersect(room.left.roundToInt(), room.top.roundToInt(), room.right.roundToInt(), room.bottom.roundToInt())
        return part.takeIf { isSeen }
    }
}

internal val LocalPlacedTrees = staticCompositionLocalOf { PlacedTrees() }

/** The window that content belongs to, also when it is Compose content or a view inside that. */
internal val LocalWindowId = staticCompositionLocalOf { 0L }
