/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/actions/VideoClickAction.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Uses Coroutines.atomicListOf<VideoClickAction>() for thread-safe concurrent registration
 *   and plugin-unload removal (matches ExtensionLoader.kt and Plugin.kt).
 * - Omits Android external player package entries (VLC/MPV Android APKs, etc.).
 */
package com.lagradost.cloudstream3.actions

import android.app.Activity
import android.content.Context
import com.lagradost.cloudstream3.ui.result.ResultEpisode
import com.lagradost.cloudstream3.utils.Coroutines.atomicListOf
import com.lagradost.cloudstream3.utils.UiText

object VideoClickActionHolder {
    @JvmField
    val `$stable`: Int = 0

    val allVideoClickActions = atomicListOf<VideoClickAction>()

    private const val ACTION_ID_OFFSET = 1000

    fun makeOptionMap(activity: Activity?, video: ResultEpisode): List<Pair<UiText, Int>> =
        allVideoClickActions.withLock {
            allVideoClickActions
                .mapIndexed { id, it -> it to id + ACTION_ID_OFFSET }
                .filter { it.first.shouldShowSafe(activity, video) }
                .map { it.first.name to it.second }
        }

    fun getActionById(id: Int): VideoClickAction? =
        allVideoClickActions.withLock { allVideoClickActions.getOrNull(id - ACTION_ID_OFFSET) }

    fun getByUniqueId(uniqueId: String): VideoClickAction? =
        allVideoClickActions.withLock { allVideoClickActions.firstOrNull { it.uniqueId() == uniqueId } }

    fun uniqueIdToId(uniqueId: String?): Int? {
        if (uniqueId == null) return null
        return allVideoClickActions.withLock {
            allVideoClickActions
                .mapIndexed { id, it -> it to id + ACTION_ID_OFFSET }
                .firstOrNull { it.first.uniqueId() == uniqueId }
                ?.second
        }
    }

    fun getPlayers(context: Context? = null): List<VideoClickAction> =
        allVideoClickActions.withLock {
            allVideoClickActions.filter { it.isPlayer && it.shouldShowSafe(context, null) }
        }
}
