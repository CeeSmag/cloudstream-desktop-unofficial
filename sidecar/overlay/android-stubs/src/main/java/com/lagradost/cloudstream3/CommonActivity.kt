/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/CommonActivity.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Preserves pinned DesktopContextProvider activity default and showToast overloads, adding
 *   UiText and @StringRes overloads, FocusDirection, screen metrics, and color/dialog events.
 * - Routes showToast messages to android.util.Log (stderr) rather than stdout to keep the
 *   JSON-RPC stdout protocol clean.
 */
package com.lagradost.cloudstream3

import android.app.Activity
import android.content.DesktopContextProvider
import android.content.res.Resources
import android.util.DisplayMetrics
import android.util.Log
import android.widget.Toast
import com.lagradost.cloudstream3.utils.Event
import com.lagradost.cloudstream3.utils.UiText
import kotlin.math.max
import kotlin.math.min

enum class FocusDirection {
    Start,
    End,
    Up,
    Down,
}

object CommonActivity {
    private const val TAG = "CommonActivity"

    @JvmField
    val `$stable`: Int = 0

    @Volatile
    var activity: Activity? = DesktopContextProvider.context as? Activity

    fun setActivityInstance(newActivity: Activity?) {
        activity = newActivity
    }

    val displayMetrics: DisplayMetrics
        get() = runCatching { DesktopContextProvider.context.resources.displayMetrics }
            .getOrElse { DisplayMetrics() }

    val screenWidth: Int
        get() = max(displayMetrics.widthPixels, displayMetrics.heightPixels)

    val screenHeight: Int
        get() = min(displayMetrics.widthPixels, displayMetrics.heightPixels)

    val screenWidthWithOrientation: Int
        get() = displayMetrics.widthPixels

    val screenHeightWithOrientation: Int
        get() = displayMetrics.heightPixels

    @Volatile
    var isPipDesired: Boolean = false

    @Volatile
    var isInPIPMode: Boolean = false

    val onColorSelectedEvent = Event<Pair<Int, Int>>()
    val onDialogDismissedEvent = Event<Int>()

    fun showToast(message: Int, duration: Int? = null) = showToast(activity, message, duration)

    fun showToast(message: String?, duration: Int? = null) {
        showToast(activity, message, duration)
    }

    fun showToast(message: UiText?, duration: Int? = null) {
        if (message == null) return
        val act = activity
        val resolved = message.asStringNull(act) ?: message.toString()
        showToast(act, resolved, duration)
    }

    fun showToast(act: Activity?, text: UiText, duration: Int) {
        val resolved = text.asStringNull(act) ?: text.toString()
        showToast(act, resolved, duration)
    }

    fun showToast(act: Activity?, message: Int, duration: Int? = null) {
        val resolved = runCatching { act?.getString(message) }.getOrNull()
        if (resolved == null) Log.w(TAG, "a message has no text here: res#$message")
        showToast(act, resolved, duration)
    }

    /** Shown over the plugin's settings while they are open; the app has no other place for it. */
    fun showToast(act: Activity?, message: String?, duration: Int? = null) {
        if (message.isNullOrBlank()) return
        Log.i(TAG, "Toast: $message")
        Toast.makeText(act, message.trim(), duration ?: Toast.LENGTH_SHORT).show()
    }
}
