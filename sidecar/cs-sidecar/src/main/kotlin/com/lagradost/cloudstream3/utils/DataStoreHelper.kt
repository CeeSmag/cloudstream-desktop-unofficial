/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/utils/DataStoreHelper.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Preserved official constants, UserPreferenceDelegate, PosDur (+ fixVisual), Int.toYear,
 *   Account, LibrarySearchResponse, SubscribedData, BookmarkedData, FavoritesData, and
 *   ResumeWatchingResult shapes with @JsonProperty and Compose $stable fields.
 * - Stripped Android R.drawable / UiImage / DownloadObjects / ResultEpisode / Toast / UI flows
 *   that cannot run on the headless sidecar JVM.
 */
package com.lagradost.cloudstream3.utils

import com.fasterxml.jackson.annotation.JsonProperty
import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKey
import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKeyClass
import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKeys
import com.lagradost.cloudstream3.CloudStreamApp.Companion.removeKey
import com.lagradost.cloudstream3.CloudStreamApp.Companion.setKey
import com.lagradost.cloudstream3.CloudStreamApp.Companion.setKeyClass
import com.lagradost.cloudstream3.DubStatus
import com.lagradost.cloudstream3.Score
import com.lagradost.cloudstream3.SearchQuality
import com.lagradost.cloudstream3.SearchResponse
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.syncproviders.SyncAPI
import com.lagradost.cloudstream3.ui.WatchType
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.util.Calendar
import java.util.Date
import java.util.GregorianCalendar
import kotlin.reflect.KClass
import kotlin.reflect.KProperty

const val VIDEO_POS_DUR = "video_pos_dur"
const val VIDEO_WATCH_STATE = "video_watch_state"
const val RESULT_WATCH_STATE = "result_watch_state"
const val RESULT_WATCH_STATE_DATA = "result_watch_state_data"
const val RESULT_SUBSCRIBED_STATE_DATA = "result_subscribed_state_data"
const val RESULT_FAVORITES_STATE_DATA = "result_favorites_state_data"
const val RESULT_RESUME_WATCHING = "result_resume_watching_2"
const val RESULT_RESUME_WATCHING_OLD = "result_resume_watching"
const val RESULT_RESUME_WATCHING_HAS_MIGRATED = "result_resume_watching_migrated"
const val RESULT_EPISODE = "result_episode"
const val RESULT_SEASON = "result_season"
const val RESULT_DUB = "result_dub"
const val KEY_RESULT_SORT = "result_sort"
const val USER_PINNED_PROVIDERS = "user_pinned_providers"

class UserPreferenceDelegate<T : Any>(
    private val key: String,
    private val default: T,
) {
    private val klass: KClass<out T> = default::class
    private val realKey get() = "${DataStoreHelper.currentAccount}/$key"

    operator fun getValue(self: Any?, property: KProperty<*>): T =
        getKeyClass(realKey, klass.java) ?: default

    operator fun setValue(
        self: Any?,
        property: KProperty<*>,
        t: T?,
    ) {
        if (t == null) {
            removeKey(realKey)
        } else {
            setKeyClass(realKey, t)
        }
    }

    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

object DataStoreHelper {
    @JvmField
    val `$stable`: Int = 0

    const val TAG = "data_store_helper"

    var accounts by PreferenceDelegate("$TAG/account", arrayOf<Account>())
    var selectedKeyIndex by PreferenceDelegate("$TAG/account_key_index", 0)
    val currentAccount: String get() = selectedKeyIndex.toString()

    private val _selectedAccountNumberFlow = MutableStateFlow(0)
    val selectedAccountNumberFlow: StateFlow<Int> = _selectedAccountNumberFlow

    var playBackSpeed: Float by UserPreferenceDelegate("playback_speed", 1.0f)
    var resizeMode: Int by UserPreferenceDelegate("resize_mode", 0)
    var librarySortingMode: Int by UserPreferenceDelegate("library_sorting_mode", 0)

    var currentHomePage: String?
        get() = getKey<String>("$currentAccount/$USER_SELECTED_HOMEPAGE_API")
        set(value) {
            val key = "$currentAccount/$USER_SELECTED_HOMEPAGE_API"
            if (value == null) {
                removeKey(key)
            } else {
                setKey(key, value)
            }
        }

    data class Account(
        @JsonProperty("keyIndex") val keyIndex: Int,
        @JsonProperty("name") val name: String,
        @JsonProperty("customImage") val customImage: String? = null,
        @JsonProperty("defaultImageIndex") val defaultImageIndex: Int,
        @JsonProperty("lockPin") val lockPin: String? = null,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class PosDur(
        @JsonProperty("position") val position: Long,
        @JsonProperty("duration") val duration: Long,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    fun PosDur.fixVisual(): PosDur {
        if (duration <= 0) return PosDur(0, duration)
        val percentage = position * 100 / duration
        return when {
            percentage <= 1 -> PosDur(0, duration)
            percentage <= 5 -> PosDur(5 * duration / 100, duration)
            percentage >= 95 -> PosDur(duration, duration)
            else -> this
        }
    }

    fun Int.toYear(): Date =
        GregorianCalendar.getInstance().also { it.set(Calendar.YEAR, this) }.time

    abstract class LibrarySearchResponse(
        override var id: Int? = null,
        open val latestUpdatedTime: Long = 0L,
        override val name: String = "",
        override val url: String = "",
        override val apiName: String = "",
        override var type: TvType? = null,
        override var posterUrl: String? = null,
        open val year: Int? = null,
        open val syncData: Map<String, String>? = null,
        override var quality: SearchQuality? = null,
        override var posterHeaders: Map<String, String>? = null,
        open val plot: String? = null,
        override var score: Score? = null,
        open val tags: List<String>? = null,
    ) : SearchResponse {
        @JsonProperty("rating", access = JsonProperty.Access.WRITE_ONLY)
        var rating: Int? = null
            set(value) {
                if (value != null) {
                    @Suppress("DEPRECATION_ERROR")
                    score = Score.fromOld(value)
                }
            }

        fun toLibraryItem(id: String? = null): SyncAPI.LibraryItem = SyncAPI.LibraryItem(
            name = name,
            url = url,
            syncId = id ?: this.id?.toString() ?: url,
            episodesCompleted = null,
            episodesTotal = null,
            personalRating = null,
            lastUpdatedUnixTime = latestUpdatedTime,
            apiName = apiName,
            type = type,
            posterUrl = posterUrl,
            posterHeaders = posterHeaders,
            quality = quality,
            releaseDate = year?.toYear(),
            id = this.id,
            plot = plot,
            score = score,
            tags = tags,
        )

        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class SubscribedData(
        @JsonProperty("subscribedTime") val subscribedTime: Long,
        @JsonProperty("lastSeenEpisodeCount") val lastSeenEpisodeCount: Map<DubStatus, Int?>,
        @JsonProperty("id") override var id: Int?,
        @JsonProperty("latestUpdatedTime") override val latestUpdatedTime: Long,
        @JsonProperty("name") override val name: String,
        @JsonProperty("url") override val url: String,
        @JsonProperty("apiName") override val apiName: String,
        @JsonProperty("type") override var type: TvType?,
        @JsonProperty("posterUrl") override var posterUrl: String?,
        @JsonProperty("year") override val year: Int?,
        @JsonProperty("syncData") override val syncData: Map<String, String>? = null,
        @JsonProperty("quality") override var quality: SearchQuality? = null,
        @JsonProperty("posterHeaders") override var posterHeaders: Map<String, String>? = null,
        @JsonProperty("plot") override val plot: String? = null,
        @JsonProperty("score") override var score: Score? = null,
        @JsonProperty("tags") override val tags: List<String>? = null,
    ) : LibrarySearchResponse(
        id, latestUpdatedTime, name, url, apiName, type, posterUrl, year, syncData, quality,
        posterHeaders, plot, score, tags,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class BookmarkedData(
        @JsonProperty("bookmarkedTime") val bookmarkedTime: Long,
        @JsonProperty("id") override var id: Int?,
        @JsonProperty("latestUpdatedTime") override val latestUpdatedTime: Long,
        @JsonProperty("name") override val name: String,
        @JsonProperty("url") override val url: String,
        @JsonProperty("apiName") override val apiName: String,
        @JsonProperty("type") override var type: TvType?,
        @JsonProperty("posterUrl") override var posterUrl: String?,
        @JsonProperty("year") override val year: Int?,
        @JsonProperty("syncData") override val syncData: Map<String, String>? = null,
        @JsonProperty("quality") override var quality: SearchQuality? = null,
        @JsonProperty("posterHeaders") override var posterHeaders: Map<String, String>? = null,
        @JsonProperty("plot") override val plot: String? = null,
        @JsonProperty("score") override var score: Score? = null,
        @JsonProperty("tags") override val tags: List<String>? = null,
    ) : LibrarySearchResponse(
        id, latestUpdatedTime, name, url, apiName, type, posterUrl, year, syncData, quality,
        posterHeaders, plot, score, tags,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class FavoritesData(
        @JsonProperty("favoritesTime") val favoritesTime: Long,
        @JsonProperty("id") override var id: Int?,
        @JsonProperty("latestUpdatedTime") override val latestUpdatedTime: Long,
        @JsonProperty("name") override val name: String,
        @JsonProperty("url") override val url: String,
        @JsonProperty("apiName") override val apiName: String,
        @JsonProperty("type") override var type: TvType?,
        @JsonProperty("posterUrl") override var posterUrl: String?,
        @JsonProperty("year") override val year: Int?,
        @JsonProperty("syncData") override val syncData: Map<String, String>? = null,
        @JsonProperty("quality") override var quality: SearchQuality? = null,
        @JsonProperty("posterHeaders") override var posterHeaders: Map<String, String>? = null,
        @JsonProperty("plot") override val plot: String? = null,
        @JsonProperty("score") override var score: Score? = null,
        @JsonProperty("tags") override val tags: List<String>? = null,
    ) : LibrarySearchResponse(
        id, latestUpdatedTime, name, url, apiName, type, posterUrl, year, syncData, quality,
        posterHeaders, plot, score, tags,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class ResumeWatchingResult(
        @JsonProperty("name") override val name: String,
        @JsonProperty("url") override val url: String,
        @JsonProperty("apiName") override val apiName: String,
        @JsonProperty("type") override var type: TvType? = null,
        @JsonProperty("posterUrl") override var posterUrl: String?,
        @JsonProperty("watchPos") val watchPos: PosDur?,
        @JsonProperty("id") override var id: Int?,
        @JsonProperty("parentId") val parentId: Int?,
        @JsonProperty("episode") val episode: Int?,
        @JsonProperty("season") val season: Int?,
        @JsonProperty("isFromDownload") val isFromDownload: Boolean,
        @JsonProperty("quality") override var quality: SearchQuality? = null,
        @JsonProperty("posterHeaders") override var posterHeaders: Map<String, String>? = null,
        @JsonProperty("score") override var score: Score? = null,
    ) : SearchResponse {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    fun getAllWatchStateIds(): List<Int>? {
        val folder = "$currentAccount/$RESULT_WATCH_STATE"
        return getKeys(folder)?.mapNotNull { it.removePrefix("$folder/").toIntOrNull() }
    }

    fun getResultWatchState(id: Int): WatchType {
        return WatchType.fromInternalId(getKey<Int>("$currentAccount/$RESULT_WATCH_STATE", id.toString()))
    }

    fun getBookmarkedData(id: Int?): BookmarkedData? {
        if (id == null) return null
        return getKey<BookmarkedData>("$currentAccount/$RESULT_WATCH_STATE_DATA", id.toString())
    }

    fun getAllFavorites(): List<FavoritesData> {
        val folder = "$currentAccount/$RESULT_FAVORITES_STATE_DATA"
        return getKeys(folder)?.mapNotNull { getKey<FavoritesData>(it) }.orEmpty()
    }

    fun getAllSubscriptions(): List<SubscribedData> {
        val folder = "$currentAccount/$RESULT_SUBSCRIBED_STATE_DATA"
        return getKeys(folder)?.mapNotNull { getKey<SubscribedData>(it) }.orEmpty()
    }
}
