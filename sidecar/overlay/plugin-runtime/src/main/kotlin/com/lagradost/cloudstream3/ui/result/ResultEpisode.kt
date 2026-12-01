/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream files:
 * - app/src/main/java/com/lagradost/cloudstream3/ui/result/ResultFragment.kt
 * - app/src/main/java/com/lagradost/cloudstream3/ui/result/ResultViewModel2.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Extracted VideoWatchState, ResultEpisode, and LinkLoadingResult data shapes for VideoClickAction
 *   binary compatibility without Android Fragment / ViewModel dependencies.
 */
package com.lagradost.cloudstream3.ui.result

import com.lagradost.cloudstream3.Score
import com.lagradost.cloudstream3.SeasonData
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.ui.player.SubtitleData
import com.lagradost.cloudstream3.utils.ExtractorLink

enum class VideoWatchState {
    None,
    Watched,
}

data class ResultEpisode(
    val headerName: String,
    val name: String?,
    val poster: String?,
    val episode: Int,
    val seasonIndex: Int?,
    val season: Int?,
    val data: String,
    val apiName: String,
    val id: Int,
    val index: Int,
    val position: Long,
    val duration: Long,
    val score: Score?,
    val description: String?,
    val isFiller: Boolean?,
    val tvType: TvType,
    val parentId: Int,
    val videoWatchState: VideoWatchState = VideoWatchState.None,
    val totalEpisodeIndex: Int? = null,
    val airDate: Long? = null,
    val runTime: Int? = null,
    val seasonData: SeasonData? = null,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

fun ResultEpisode.getRealPosition(): Long {
    if (duration <= 0) return 0
    val percentage = position * 100 / duration
    if (percentage <= 5 || percentage >= 95) return 0
    return position
}

fun ResultEpisode.getDisplayPosition(): Long {
    if (duration <= 0) return 0
    val percentage = position * 100 / duration
    if (percentage <= 1) return 0
    if (percentage <= 5) return 5 * duration / 100
    if (percentage >= 95) return duration
    return position
}

data class LinkLoadingResult(
    val links: List<ExtractorLink>,
    val subs: List<SubtitleData>,
    val syncData: HashMap<String, String>,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}
