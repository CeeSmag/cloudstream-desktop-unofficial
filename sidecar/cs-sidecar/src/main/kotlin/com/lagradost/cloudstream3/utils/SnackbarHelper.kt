/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/utils/SnackbarHelper.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Routes snackbar messages to SidecarLog.debug (stderr) without Android Material Snackbar UI.
 */
package com.lagradost.cloudstream3.utils

import android.app.Activity
import sidecar.SidecarLog

object SnackbarHelper {
    @JvmField
    val `$stable`: Int = 0

    const val LENGTH_SHORT: Int = -1
    const val LENGTH_LONG: Int = 0

    fun showSnackbar(
        act: Activity?,
        message: UiText,
        duration: Int = LENGTH_SHORT,
        actionText: UiText? = null,
        actionCallback: (() -> Unit)? = null,
    ) {
        val resolved = message.asStringNull(act) ?: message.toString()
        val action = actionText?.asStringNull(act) ?: actionText?.toString()
        showSnackbar(act, resolved, duration, action, actionCallback)
    }

    fun showSnackbar(
        act: Activity?,
        message: Int,
        duration: Int = LENGTH_SHORT,
        actionText: Int? = null,
        actionCallback: (() -> Unit)? = null,
    ) {
        val resolved = runCatching { act?.getString(message) }.getOrNull() ?: "res#$message"
        val action = actionText?.let { runCatching { act?.getString(it) }.getOrNull() ?: "res#$it" }
        showSnackbar(act, resolved, duration, action, actionCallback)
    }

    fun showSnackbar(
        act: Activity?,
        message: String?,
        duration: Int = LENGTH_SHORT,
        actionText: String? = null,
        actionCallback: (() -> Unit)? = null,
    ) {
        if (message.isNullOrBlank()) return
        SidecarLog.debug { "Snackbar: $message" }
    }
}
