package com.lagradost.cloudstream3.syncproviders.providers

import com.fasterxml.jackson.annotation.JsonProperty
import com.lagradost.cloudstream3.syncproviders.SyncAPI

/**
 * The AniList service stub for desktop extension loading.
 *
 * No account or sync methods (the desktop app has no AniList account), but the official app's
 * (app/.../syncproviders/providers/AniListApi.kt) nested data classes that plugins read AniList
 * answers into are kept, same names, fields, order and JSON names: MultiSource, TorrentSite and
 * AnimeSiteA parse AniList recommendations, titles and covers into them, and without them every getter
 * on the empty ghost class failed with `NoSuchMethodError`.
 *
 * The official build compiles these with the Compose compiler, which adds a static `$stable` field
 * to each stable class; plugin Compose code reads it on the five classes below that have it.
 */
class AniListApi : SyncAPI() {
    override val name = "AniList"
    override val idPrefix = "anilist"

    data class Title(
        @JsonProperty("english") val english: String?,
        @JsonProperty("romaji") val romaji: String?,
    ) {
        companion object {
            @JvmField val `$stable`: Int = 0
        }
    }

    data class CoverImage(
        @JsonProperty("medium") val medium: String?,
        @JsonProperty("large") val large: String?,
        @JsonProperty("extraLarge") val extraLarge: String?,
    ) {
        companion object {
            @JvmField val `$stable`: Int = 0
        }
    }

    data class RecommendedMedia(
        @JsonProperty("id") val id: Int?,
        @JsonProperty("title") val title: MediaTitle?,
        @JsonProperty("coverImage") val coverImage: MediaCoverImage?,
    )

    data class RecommendationConnection(
        @JsonProperty("edges") val edges: List<RecommendationEdge> = emptyList(),
        @JsonProperty("nodes") val nodes: List<Recommendation> = emptyList(),
    ) {
        companion object {
            @JvmField val `$stable`: Int = 0
        }
    }

    data class RecommendationEdge(
        @JsonProperty("node") val node: Recommendation,
    )

    data class Recommendation(
        @JsonProperty("mediaRecommendation") val mediaRecommendation: RecommendedMedia?,
    )

    data class MediaCoverImage(
        @JsonProperty("extraLarge") val extraLarge: String?,
        @JsonProperty("large") val large: String?,
        @JsonProperty("medium") val medium: String?,
        @JsonProperty("color") val color: String?,
    )

    data class SeasonNextAiringEpisode(
        @JsonProperty("episode") val episode: Int?,
        @JsonProperty("timeUntilAiring") val timeUntilAiring: Int?,
    ) {
        companion object {
            @JvmField val `$stable`: Int = 0
        }
    }

    data class MediaTitle(
        @JsonProperty("romaji") val romaji: String?,
        @JsonProperty("english") val english: String?,
        @JsonProperty("native") val native: String?,
        @JsonProperty("userPreferred") val userPreferred: String?,
    )

    data class LikePageInfo(
        @JsonProperty("total") val total: Int?,
        @JsonProperty("currentPage") val currentPage: Int?,
        @JsonProperty("lastPage") val lastPage: Int?,
        @JsonProperty("perPage") val perPage: Int?,
        @JsonProperty("hasNextPage") val hasNextPage: Boolean?,
    ) {
        companion object {
            @JvmField val `$stable`: Int = 0
        }
    }
}
