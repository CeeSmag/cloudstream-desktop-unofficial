/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/ui/settings/Globals.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Desktop defaults to TV/landscape layout as in the pinned desktop client stub.
 * - Added beneneCount, updateTv(), and Compose $stable field.
 */
package com.lagradost.cloudstream3.ui.settings

import android.content.Context

object Globals {
    @JvmField
    val `$stable`: Int = 0

    @Volatile
    var beneneCount: Int = 0

    const val PHONE: Int = 0b00001
    const val TV: Int = 0b00010
    const val EMULATOR: Int = 0b00100

    fun Context.updateTv() {
        // Desktop layout remains TV/landscape.
    }

    fun isLayout(flags: Int): Boolean = (TV and flags) != 0

    fun isLandscape(): Boolean = true
}
