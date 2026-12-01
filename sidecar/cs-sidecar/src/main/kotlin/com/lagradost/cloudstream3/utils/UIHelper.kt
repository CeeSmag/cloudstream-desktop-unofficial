/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/utils/UIHelper.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Preserves display-density helpers (toPx/toDp), span count, and safe no-op stubs for
 *   clipboard, keyboard, permissions, colors, and activity navigation.
 * - Security: clipboardHelper and openActivity are no-ops so plugins cannot hijack the desktop
 *   clipboard or launch arbitrary intents.
 */
package com.lagradost.cloudstream3.utils

import android.app.Activity
import android.content.Context
import android.content.DesktopContextProvider
import android.content.Intent
import android.os.Bundle
import android.view.View
import sidecar.SidecarLog

object UIHelper {
    @JvmField
    val `$stable`: Int = 0

    private fun density(): Float =
        runCatching { DesktopContextProvider.context.resources.displayMetrics.density }
            .getOrDefault(1f)
            .takeIf { it > 0f } ?: 1f

    val Int.toPx: Int
        get() = (this * density()).toInt()

    val Float.toPx: Float
        get() = this * density()

    val Int.toDp: Int
        get() = (this / density()).toInt()

    val Float.toDp: Float
        get() = this / density()

    fun Context.checkWrite(): Boolean = false

    fun Activity.requestRW() {
        // No-op on desktop sidecar.
    }

    /** Safe no-op on desktop: plugins cannot write to the system clipboard. */
    fun clipboardHelper(label: UiText, text: CharSequence) {
        SidecarLog.debug { "UIHelper.clipboardHelper ignored on desktop (${label})" }
    }

    fun Context.getSpanCount(isHorizontal: Boolean = false): Int =
        if (isHorizontal) 3 else 6

    fun Activity.hideKeyboard() {
        // No-op on desktop sidecar.
    }

    fun View?.setAppBarNoScrollFlagsOnTV() {
        // No-op on desktop sidecar.
    }

    fun Context.openActivity(activity: Class<*>, args: Bundle? = null, baseIntent: Intent? = null) {
        SidecarLog.debug { "UIHelper.openActivity ignored on desktop (${activity.name})" }
    }

    fun Context.getResourceColor(resource: Int, alphaFactor: Float = 1f): Int =
        colorFromAttribute(resource)

    fun Context.colorFromAttribute(attribute: Int): Int = 0
}
