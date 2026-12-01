/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/actions/VideoClickAction.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Kept open class (with zero-arg constructor) so both official plugin subclasses and existing
 *   zero-arg compatibility callers instantiate cleanly.
 * - Aligned name: UiText, sourceTypes, uniqueId(), shouldShow/shouldShowSafe, runAction/runActionSafe.
 * - launch() and launchResult() are safe no-ops on desktop (no arbitrary Android Intents/activities).
 */
package com.lagradost.cloudstream3.actions

import android.content.Context
import android.content.Intent
import android.os.Bundle
import com.lagradost.cloudstream3.mvvm.logError
import com.lagradost.cloudstream3.ui.result.LinkLoadingResult
import com.lagradost.cloudstream3.ui.result.ResultEpisode
import com.lagradost.cloudstream3.utils.Coroutines.ioSafe
import com.lagradost.cloudstream3.utils.ExtractorLinkType
import com.lagradost.cloudstream3.utils.UiText
import com.lagradost.cloudstream3.utils.txt
import java.util.concurrent.Callable

open class VideoClickAction {
    open val name: UiText = txt("")

    /** If true, the app will show dialog to select source - result.links[index]. */
    open val oneSource: Boolean = false

    /** If true, this action could be selected as default player in settings. */
    open val isPlayer: Boolean = false

    /** Which type of sources this action can handle. */
    open val sourceTypes: Set<ExtractorLinkType> = ExtractorLinkType.entries.toSet()

    /** Determines which plugin a given action is from (full path to the plugin). */
    var sourcePlugin: String? = null

    @Throws(Exception::class)
    suspend fun <T> uiThread(callable: Callable<T>): T? = callable.call()

    /** Safe no-op on desktop: plugins cannot launch arbitrary Android activities for result. */
    @Throws(Exception::class)
    suspend fun launchResult(intent: Intent?, options: Any? = null) {
        // Intentionally no-op on headless desktop sidecar.
    }

    /** Safe no-op on desktop: plugins cannot launch arbitrary Android activities. */
    @Throws(Exception::class)
    suspend fun launch(intent: Intent?, bundle: Bundle? = null) {
        // Intentionally no-op on headless desktop sidecar.
    }

    fun uniqueId(): String = "$sourcePlugin:${this::class.qualifiedName}"

    @Throws(Exception::class)
    open fun shouldShow(context: Context?, video: ResultEpisode?): Boolean = false

    fun shouldShowSafe(context: Context?, video: ResultEpisode?): Boolean {
        return try {
            shouldShow(context, video)
        } catch (t: Throwable) {
            logError(t)
            false
        }
    }

    @Throws(Exception::class)
    open suspend fun runAction(
        context: Context?,
        video: ResultEpisode,
        result: LinkLoadingResult,
        index: Int?,
    ) {
        // Default no-op for compatibility subclasses that only register metadata.
    }

    fun runActionSafe(
        context: Context?,
        video: ResultEpisode,
        result: LinkLoadingResult,
        index: Int?,
    ) = ioSafe {
        try {
            runAction(context, video, result, index)
        } catch (t: Throwable) {
            logError(t)
        }
    }

    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}
