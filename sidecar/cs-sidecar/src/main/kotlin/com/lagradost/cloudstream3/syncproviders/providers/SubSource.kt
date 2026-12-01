/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/syncproviders/providers/SubSource.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Removed kotlinx.serialization annotations (Jackson @JsonProperty preserved).
 */
package com.lagradost.cloudstream3.syncproviders.providers

import com.fasterxml.jackson.annotation.JsonProperty
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.subtitles.AbstractSubtitleEntities
import com.lagradost.cloudstream3.subtitles.SubtitleResource
import com.lagradost.cloudstream3.syncproviders.AuthData
import com.lagradost.cloudstream3.syncproviders.SubtitleAPI
import com.lagradost.cloudstream3.utils.SubtitleHelper
import java.util.Locale
import java.util.concurrent.TimeUnit

class SubSourceApi : SubtitleAPI() {
    override val name = "SubSource"
    override val idPrefix = "subsource"
    override val requiresLogin = false

    companion object {
        @JvmField
        val `$stable`: Int = 0

        const val APIURL = "https://api.subsource.net/v1"
    }

    override suspend fun search(
        auth: AuthData?,
        query: AbstractSubtitleEntities.SubtitleSearch,
    ): List<AbstractSubtitleEntities.SubtitleEntity>? {
        val imdbId = query.imdbId ?: return null
        val queryLang = SubtitleHelper.fromTagToEnglishLanguageName(query.lang)
        val type = if ((query.seasonNumber ?: 0) > 0) TvType.TvSeries else TvType.Movie

        val searchResponse = app.post(
            url = "$APIURL/movie/search",
            json = mapOf(
                "includeSeasons" to false,
                "limit" to 15,
                "query" to imdbId,
                "signal" to "{}",
            ),
            cacheTime = 120,
            cacheUnit = TimeUnit.MINUTES,
        ).parsedSafe<SearchRoot>() ?: return null

        val firstResult = searchResponse.results.firstOrNull() ?: return null
        val apiResponse = app.get(
            url = "$APIURL${firstResult.link.replace("series", "subtitles")}",
            cacheTime = 120,
            cacheUnit = TimeUnit.MINUTES,
        ).parsedSafe<ItemRoot>() ?: return null

        val filteredSubtitles = apiResponse.subtitles.filter { sub ->
            sub.releaseType != "trailer" && sub.language.equals(queryLang, true)
        }

        val subtitles = if (type == TvType.Movie) {
            filteredSubtitles
        } else {
            val shouldContain = String.format(Locale.ROOT, "E%02d", query.epNumber ?: 0)
            filteredSubtitles.filter { sub -> sub.releaseInfo.contains(shouldContain) }
        }

        return subtitles.map { subtitle ->
            AbstractSubtitleEntities.SubtitleEntity(
                idPrefix = this.idPrefix,
                name = subtitle.releaseInfo,
                lang = subtitle.language,
                data = subtitle.link,
                type = type,
                source = this.name,
                epNumber = query.epNumber,
                seasonNumber = query.seasonNumber,
                isHearingImpaired = subtitle.hearingImpaired == 1,
            )
        }
    }

    override suspend fun SubtitleResource.getResources(
        auth: AuthData?,
        subtitle: AbstractSubtitleEntities.SubtitleEntity,
    ) {
        val data = app.get("$APIURL/subtitle/${subtitle.data}").parsedSafe<DownloadRoot>() ?: return
        this.addZipUrl("$APIURL/subtitle/download/${data.subtitle.downloadToken}") { name, _ -> name }
    }

    data class SearchRoot(
        @JsonProperty("success") var success: Boolean? = null,
        @JsonProperty("results") var results: ArrayList<Results> = arrayListOf(),
        @JsonProperty("users") var users: ArrayList<Users> = arrayListOf(),
    )

    data class Users(
        @JsonProperty("id") var id: Int? = null,
        @JsonProperty("displayname") var displayname: String? = null,
        @JsonProperty("avatar") var avatar: String? = null,
        @JsonProperty("badges") var badges: ArrayList<String> = arrayListOf(),
    )

    data class Results(
        @JsonProperty("id") var id: Int? = null,
        @JsonProperty("title") var title: String? = null,
        @JsonProperty("type") var type: String? = null,
        @JsonProperty("link") var link: String,
        @JsonProperty("releaseYear") var releaseYear: Int? = null,
        @JsonProperty("poster") var poster: String? = null,
        @JsonProperty("subtitleCount") var subtitleCount: String? = null,
        @JsonProperty("rating") var rating: Double? = null,
        @JsonProperty("cast") var cast: ArrayList<String> = arrayListOf(),
        @JsonProperty("genres") var genres: ArrayList<String> = arrayListOf(),
        @JsonProperty("score") var score: Double? = null,
    )

    data class ItemRoot(
        @JsonProperty("subtitles") var subtitles: ArrayList<Subtitles>,
    )

    data class Subtitles(
        @JsonProperty("id") var id: Int? = null,
        @JsonProperty("language") var language: String,
        @JsonProperty("release_type") var releaseType: String? = null,
        @JsonProperty("release_info") var releaseInfo: String,
        @JsonProperty("upload_date") var uploadDate: String? = null,
        @JsonProperty("hearing_impaired") var hearingImpaired: Int? = null,
        @JsonProperty("caption") var caption: String? = null,
        @JsonProperty("rating") var rating: String? = null,
        @JsonProperty("uploader_id") var uploaderId: Int? = null,
        @JsonProperty("uploader_displayname") var uploaderDisplayname: String? = null,
        @JsonProperty("uploader_badges") var uploaderBadges: ArrayList<String> = arrayListOf(),
        @JsonProperty("link") var link: String,
        @JsonProperty("production_type") var productionType: String? = null,
        @JsonProperty("last_subtitle") var lastSubtitle: Boolean? = null,
    )

    data class DownloadRoot(
        @JsonProperty("subtitle") var subtitle: Subtitle,
    )

    data class Subtitle(
        @JsonProperty("id") var id: Int? = null,
        @JsonProperty("uploaded_at") var uploadedAt: String? = null,
        @JsonProperty("language") var language: String? = null,
        @JsonProperty("rating") var rating: String? = null,
        @JsonProperty("uploaded_by") var uploadedBy: Int? = null,
        @JsonProperty("release_info") var releaseInfo: ArrayList<String> = arrayListOf(),
        @JsonProperty("commentary") var commentary: String? = null,
        @JsonProperty("files") var files: String? = null,
        @JsonProperty("size") var size: String? = null,
        @JsonProperty("downloads") var downloads: Int? = null,
        @JsonProperty("comments") var comments: Int? = null,
        @JsonProperty("production_type") var productionType: String? = null,
        @JsonProperty("release_type") var releaseType: String? = null,
        @JsonProperty("episode") var episode: String? = null,
        @JsonProperty("hearing_impaired") var hearingImpaired: Int? = null,
        @JsonProperty("foreign_parts") var foreignParts: String? = null,
        @JsonProperty("framerate") var framerate: String? = null,
        @JsonProperty("preview") var preview: String? = null,
        @JsonProperty("user_uploaded") var userUploaded: Boolean? = null,
        @JsonProperty("download_token") var downloadToken: String,
    )
}
