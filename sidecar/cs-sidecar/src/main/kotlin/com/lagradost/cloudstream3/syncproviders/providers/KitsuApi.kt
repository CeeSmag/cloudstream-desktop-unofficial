/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/syncproviders/providers/KitsuApi.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Removed kotlinx.serialization and Android R references.
 * - Made object Kitsu.cache a ConcurrentHashMap and isEnabled @Volatile for thread-safe
 *   concurrent plugin episode lookups.
 */
package com.lagradost.cloudstream3.syncproviders.providers

import com.fasterxml.jackson.annotation.JsonProperty
import com.lagradost.cloudstream3.APIHolder
import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKey
import com.lagradost.cloudstream3.CloudStreamApp.Companion.setKey
import com.lagradost.cloudstream3.Score
import com.lagradost.cloudstream3.ShowStatus
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.mvvm.logError
import com.lagradost.cloudstream3.syncproviders.AuthData
import com.lagradost.cloudstream3.syncproviders.AuthLoginRequirement
import com.lagradost.cloudstream3.syncproviders.AuthLoginResponse
import com.lagradost.cloudstream3.syncproviders.AuthToken
import com.lagradost.cloudstream3.syncproviders.AuthUser
import com.lagradost.cloudstream3.syncproviders.SyncAPI
import com.lagradost.cloudstream3.syncproviders.SyncIdName
import com.lagradost.cloudstream3.ui.SyncWatchType
import com.lagradost.cloudstream3.ui.library.ListSorting
import com.lagradost.cloudstream3.utils.AppUtils.toJson
import com.lagradost.cloudstream3.utils.txt
import okhttp3.Interceptor
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.text.SimpleDateFormat
import java.time.LocalDate
import java.time.ZoneId
import java.util.Date
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap

const val KITSU_MAX_SEARCH_LIMIT = 20

class KitsuApi : SyncAPI() {
    override var name = "Kitsu"
    override val idPrefix = "kitsu"

    private val apiUrl = "https://kitsu.io/api/edge"
    private val fallbackApiUrl = "https://kitsu.app/api/edge"
    private val oauthUrl = "https://kitsu.io/api/oauth"
    private val fallbackOauthUrl = "https://kitsu.app/api/oauth"
    override val hasInApp = true
    override val mainUrl = "https://kitsu.app"
    override val icon: Int = 0
    override val syncIdName = SyncIdName.Kitsu
    override val createAccountUrl = mainUrl

    override val supportedWatchTypes = setOf(
        SyncWatchType.WATCHING,
        SyncWatchType.COMPLETED,
        SyncWatchType.PLANTOWATCH,
        SyncWatchType.DROPPED,
        SyncWatchType.ONHOLD,
        SyncWatchType.NONE,
    )

    override val inAppLoginRequirement = AuthLoginRequirement(
        password = true,
        email = true,
    )

    private class FallbackInterceptor(
        private val apiUrl: String,
        private val fallbackApiUrl: String,
    ) : Interceptor {
        override fun intercept(chain: Interceptor.Chain): Response {
            val request: Request = chain.request()
            try {
                val response = chain.proceed(request)
                if (response.isSuccessful) return response
                response.close()
            } catch (_: Exception) {
            }
            val fallbackRequest: Request = request.newBuilder()
                .url(request.url.toString().replaceFirst(apiUrl, fallbackApiUrl))
                .build()
            return chain.proceed(fallbackRequest)
        }
    }

    private val apiFallbackInterceptor = FallbackInterceptor(apiUrl, fallbackApiUrl)
    private val oauthFallbackInterceptor = FallbackInterceptor(oauthUrl, fallbackOauthUrl)

    override suspend fun login(form: AuthLoginResponse): AuthToken? = null

    override suspend fun refreshToken(token: AuthToken): AuthToken? = null

    override suspend fun user(token: AuthToken?): AuthUser? {
        val user = app.get(
            "$apiUrl/users?filter[self]=true",
            headers = mapOf("Authorization" to "Bearer ${token?.accessToken ?: return null}"),
            cacheTime = 0,
            interceptor = apiFallbackInterceptor,
        ).parsed<KitsuResponse>()
        if (user.data.isEmpty()) return null
        return AuthUser(
            id = user.data[0].id.toInt(),
            name = user.data[0].attributes.name,
            profilePicture = user.data[0].attributes.avatar?.original,
        )
    }

    override suspend fun search(auth: AuthData?, query: String): List<SyncSearchResult>? {
        val token = auth?.token?.accessToken ?: return null
        val animeSelectedFields = arrayOf("titles", "canonicalTitle", "posterImage", "episodeCount")
        val url = "$apiUrl/anime?filter[text]=$query&page[limit]=$KITSU_MAX_SEARCH_LIMIT&fields[anime]=${animeSelectedFields.joinToString(",")}"
        val res = app.get(
            url,
            headers = mapOf("Authorization" to "Bearer $token"),
            cacheTime = 0,
            interceptor = apiFallbackInterceptor,
        ).parsed<KitsuResponse>()
        return res.data.map {
            val attributes = it.attributes
            val title = attributes.canonicalTitle ?: attributes.titles?.enJp ?: attributes.titles?.jaJp ?: "No title"
            SyncSearchResult(
                title,
                this.name,
                it.id,
                "$mainUrl/anime/${it.id}/",
                attributes.posterImage?.large ?: attributes.posterImage?.medium,
            )
        }
    }

    override suspend fun load(auth: AuthData?, id: String): SyncResult? {
        val token = auth?.token?.accessToken ?: return null
        if (id.toIntOrNull() == null) return null

        data class SingleKitsuResponse(@JsonProperty("data") val data: KitsuNode)

        val anime = app.get(
            "$apiUrl/anime/$id",
            headers = mapOf("Authorization" to "Bearer $token"),
            interceptor = apiFallbackInterceptor,
        ).parsed<SingleKitsuResponse>().data.attributes

        return SyncResult(
            id = id,
            totalEpisodes = anime.episodeCount,
            title = anime.canonicalTitle ?: anime.titles?.enJp ?: anime.titles?.jaJp.orEmpty(),
            publicScore = Score.from(anime.ratingTwenty, 20),
            duration = anime.episodeLength,
            synopsis = anime.synopsis,
            airStatus = when (anime.status) {
                "finished" -> ShowStatus.Completed
                "current" -> ShowStatus.Ongoing
                else -> null
            },
            startDate = anime.startDate?.let { runCatching { LocalDate.parse(it).toEpochDay() }.getOrNull() },
            endDate = anime.endDate?.let { runCatching { LocalDate.parse(it).toEpochDay() }.getOrNull() },
        )
    }

    override suspend fun status(auth: AuthData?, id: String): AbstractSyncStatus? {
        val accessToken = auth?.token?.accessToken ?: return null
        val userId = auth.user.id
        val selectedFields = arrayOf("status", "ratingTwenty", "progress")
        val url = "$apiUrl/library-entries?filter[userId]=$userId&filter[animeId]=$id&fields[libraryEntries]=${selectedFields.joinToString(",")}"
        val anime = app.get(
            url,
            headers = mapOf("Authorization" to "Bearer $accessToken"),
            interceptor = apiFallbackInterceptor,
        ).parsed<KitsuResponse>().data.firstOrNull()?.attributes
            ?: return SyncStatus(score = null, status = SyncWatchType.NONE, isFavorite = null, watchedEpisodes = null)

        return SyncStatus(
            score = Score.from(anime.ratingTwenty, 20),
            status = SyncWatchType.fromInternalId(kitsuStatusAsString.indexOf(anime.status)),
            isFavorite = null,
            watchedEpisodes = anime.progress,
        )
    }

    suspend fun getAnimeIdByTitle(title: String): String? {
        val animeSelectedFields = arrayOf("titles", "canonicalTitle")
        val url = "$apiUrl/anime?filter[text]=$title&page[limit]=$KITSU_MAX_SEARCH_LIMIT&fields[anime]=${animeSelectedFields.joinToString(",")}"
        val res = app.get(url, interceptor = apiFallbackInterceptor).parsed<KitsuResponse>()
        return res.data.firstOrNull()?.id
    }

    override fun urlToId(url: String): String? =
        Regex("""/anime/((.*)/|(.*))""").find(url)?.groupValues?.firstOrNull()

    override suspend fun updateStatus(
        auth: AuthData?,
        id: String,
        newStatus: AbstractSyncStatus,
    ): Boolean {
        return setScoreRequest(
            auth ?: return false,
            id.toIntOrNull() ?: return false,
            fromIntToAnimeStatus(newStatus.status),
            newStatus.score?.toInt(20),
            newStatus.watchedEpisodes,
        )
    }

    private suspend fun setScoreRequest(
        auth: AuthData,
        id: Int,
        status: KitsuStatusType? = null,
        score: Int? = null,
        numWatchedEpisodes: Int? = null,
    ): Boolean {
        val libraryEntryId = getAnimeLibraryEntryId(auth, id)
        if (libraryEntryId != null) {
            if (status == null || status == KitsuStatusType.None) {
                return app.delete(
                    "$apiUrl/library-entries/$libraryEntryId",
                    headers = mapOf("Authorization" to "Bearer ${auth.token.accessToken}"),
                    interceptor = apiFallbackInterceptor,
                ).isSuccessful
            }
            return setScoreRequest(
                auth,
                libraryEntryId,
                kitsuStatusAsString[maxOf(0, status.value)],
                score,
                numWatchedEpisodes,
            )
        }

        val data = mapOf(
            "data" to mapOf(
                "type" to "libraryEntries",
                "attributes" to mapOf(
                    "ratingTwenty" to score,
                    "progress" to numWatchedEpisodes,
                    "status" to if (status == null) null else kitsuStatusAsString[maxOf(0, status.value)],
                ),
                "relationships" to mapOf(
                    "anime" to mapOf("data" to mapOf("type" to "anime", "id" to id.toString())),
                    "user" to mapOf("data" to mapOf("type" to "users", "id" to auth.user.id)),
                ),
            ),
        )
        return app.post(
            "$apiUrl/library-entries",
            headers = mapOf(
                "content-type" to "application/vnd.api+json",
                "Authorization" to "Bearer ${auth.token.accessToken}",
            ),
            requestBody = data.toJson().toRequestBody(),
            interceptor = apiFallbackInterceptor,
        ).isSuccessful
    }

    private suspend fun setScoreRequest(
        auth: AuthData,
        id: Int,
        status: String? = null,
        score: Int? = null,
        numWatchedEpisodes: Int? = null,
    ): Boolean {
        val data = mapOf(
            "data" to mapOf(
                "type" to "libraryEntries",
                "id" to id.toString(),
                "attributes" to mapOf(
                    "ratingTwenty" to score,
                    "progress" to numWatchedEpisodes,
                    "status" to status,
                ),
            ),
        )
        return app.patch(
            "$apiUrl/library-entries/$id",
            headers = mapOf(
                "content-type" to "application/vnd.api+json",
                "Authorization" to "Bearer ${auth.token.accessToken}",
            ),
            requestBody = data.toJson().toRequestBody(),
            interceptor = apiFallbackInterceptor,
        ).isSuccessful
    }

    private suspend fun getAnimeLibraryEntryId(auth: AuthData, id: Int): Int? {
        val res = app.get(
            "$apiUrl/library-entries?filter[userId]=${auth.user.id}&filter[animeId]=$id",
            headers = mapOf("Authorization" to "Bearer ${auth.token.accessToken}"),
            interceptor = apiFallbackInterceptor,
        ).parsed<KitsuResponse>().data.firstOrNull() ?: return null
        return res.id.toInt()
    }

    override suspend fun library(auth: AuthData?): LibraryMetadata? {
        val list = getKitsuAnimeListSmart(auth ?: return null)?.groupBy {
            convertToStatus(it.attributes.status ?: "").stringRes
        }?.mapValues { group ->
            group.value.map { it.toLibraryItem() }
        } ?: emptyMap()

        val baseMap = KitsuStatusType.entries.filter { it.value >= 0 }.associate {
            it.stringRes to emptyList<LibraryItem>()
        }

        return LibraryMetadata(
            (baseMap + list).map { LibraryList(txt(it.key), it.value) },
            setOf(
                ListSorting.AlphabeticalA,
                ListSorting.AlphabeticalZ,
                ListSorting.UpdatedNew,
                ListSorting.UpdatedOld,
                ListSorting.ReleaseDateNew,
                ListSorting.ReleaseDateOld,
                ListSorting.RatingHigh,
                ListSorting.RatingLow,
            ),
        )
    }

    private suspend fun getKitsuAnimeListSmart(auth: AuthData): Array<KitsuNode>? {
        return if (requireLibraryRefresh) {
            val list = getKitsuAnimeList(auth.token, auth.user.id)
            setKey(KITSU_CACHED_LIST, auth.user.id.toString(), list)
            list
        } else {
            getKey<Array<KitsuNode>>(KITSU_CACHED_LIST, auth.user.id.toString())
        }
    }

    private suspend fun getKitsuAnimeList(token: AuthToken, userId: Int): Array<KitsuNode> {
        val animeSelectedFields = arrayOf("titles", "canonicalTitle", "posterImage", "synopsis", "startDate", "endDate", "episodeCount")
        val libraryEntriesSelectedFields = arrayOf("progress", "ratingTwenty", "updatedAt", "status")
        var url = "$apiUrl/library-entries?filter[userId]=$userId&filter[kind]=anime&include=anime&page[limit]=500&page[offset]=0&fields[anime]=${animeSelectedFields.joinToString(",")}&fields[libraryEntries]=${libraryEntriesSelectedFields.joinToString(",")}"
        val fullList = mutableListOf<KitsuNode>()
        while (true) {
            val data: KitsuResponse = getKitsuAnimeListSlice(token, url)
            data.data.forEachIndexed { index, value ->
                value.anime = data.included?.getOrNull(index)
            }
            fullList.addAll(data.data)
            url = data.links?.next ?: break
        }
        return fullList.toTypedArray()
    }

    private suspend fun getKitsuAnimeListSlice(token: AuthToken, url: String): KitsuResponse {
        return app.get(
            url,
            headers = mapOf("Authorization" to "Bearer ${token.accessToken}"),
            interceptor = apiFallbackInterceptor,
        ).parsed<KitsuResponse>()
    }

    data class ResponseToken(
        @JsonProperty("token_type") val tokenType: String,
        @JsonProperty("expires_in") val expiresIn: Int,
        @JsonProperty("access_token") val accessToken: String,
        @JsonProperty("refresh_token") val refreshToken: String,
    )

    data class KitsuNode(
        @JsonProperty("id") val id: String,
        @JsonProperty("attributes") val attributes: KitsuNodeAttributes,
        @JsonProperty("relationships") val relationships: KitsuRelationships?,
        @JsonProperty("anime") var anime: KitsuAnimeData?,
    ) {
        fun toLibraryItem(): LibraryItem {
            val animeItem = this.anime
            val startDate = animeItem?.attributes?.startDate
            val posterImage = animeItem?.attributes?.posterImage
            val canonicalTitle = animeItem?.attributes?.canonicalTitle
            val titles = animeItem?.attributes?.titles
            return LibraryItem(
                canonicalTitle ?: titles?.enJp ?: titles?.jaJp.orEmpty(),
                "https://kitsu.app/anime/${animeItem?.id}/",
                this.id,
                this.attributes.progress,
                animeItem?.attributes?.episodeCount,
                Score.from(this.attributes.ratingTwenty, 20),
                parseDateLong(this.attributes.updatedAt),
                "Kitsu",
                TvType.Anime,
                posterImage?.large ?: posterImage?.medium,
                null,
                null,
                plot = animeItem?.attributes?.synopsis,
                releaseDate = if (startDate == null) null else try {
                    Date.from(LocalDate.parse(startDate).atStartOfDay().atZone(ZoneId.systemDefault()).toInstant())
                } catch (_: RuntimeException) {
                    null
                },
            )
        }
    }

    data class KitsuAnimeAttributes(
        @JsonProperty("titles") val titles: KitsuTitles?,
        @JsonProperty("canonicalTitle") val canonicalTitle: String?,
        @JsonProperty("posterImage") val posterImage: KitsuPosterImage?,
        @JsonProperty("synopsis") val synopsis: String?,
        @JsonProperty("startDate") val startDate: String?,
        @JsonProperty("endDate") val endDate: String?,
        @JsonProperty("episodeCount") val episodeCount: Int?,
        @JsonProperty("episodeLength") val episodeLength: Int?,
    )

    data class KitsuAnimeData(
        @JsonProperty("id") val id: String,
        @JsonProperty("attributes") val attributes: KitsuAnimeAttributes,
    )

    data class KitsuNodeAttributes(
        @JsonProperty("titles") val titles: KitsuTitles?,
        @JsonProperty("canonicalTitle") val canonicalTitle: String?,
        @JsonProperty("posterImage") val posterImage: KitsuPosterImage?,
        @JsonProperty("synopsis") val synopsis: String?,
        @JsonProperty("startDate") val startDate: String?,
        @JsonProperty("endDate") val endDate: String?,
        @JsonProperty("episodeCount") val episodeCount: Int?,
        @JsonProperty("episodeLength") val episodeLength: Int?,
        @JsonProperty("name") val name: String?,
        @JsonProperty("location") val location: String?,
        @JsonProperty("createdAt") val createdAt: String?,
        @JsonProperty("avatar") val avatar: KitsuUserAvatar?,
        @JsonProperty("progress") val progress: Int?,
        @JsonProperty("ratingTwenty") val ratingTwenty: Int?,
        @JsonProperty("updatedAt") val updatedAt: String?,
        @JsonProperty("status") val status: String?,
    )

    data class KitsuRelationships(@JsonProperty("anime") val anime: KitsuRelationshipsAnime?)
    data class KitsuRelationshipsAnime(@JsonProperty("links") val links: KitsuLinks?)

    data class KitsuPosterImage(
        @JsonProperty("large") val large: String?,
        @JsonProperty("medium") val medium: String?,
    )

    data class KitsuTitles(
        @JsonProperty("en_jp") val enJp: String?,
        @JsonProperty("ja_jp") val jaJp: String?,
    )

    data class KitsuUserAvatar(@JsonProperty("original") val original: String?)

    data class KitsuLinks(
        @JsonProperty("first") val first: String?,
        @JsonProperty("next") val next: String?,
        @JsonProperty("last") val last: String?,
        @JsonProperty("related") val related: String?,
    )

    data class KitsuResponse(
        @JsonProperty("links") val links: KitsuLinks?,
        @JsonProperty("data") val data: List<KitsuNode>,
        @JsonProperty("included") val included: List<KitsuAnimeData>?,
    )

    companion object {
        @JvmField
        val `$stable`: Int = 0

        const val KITSU_CACHED_LIST: String = "kitsu_cached_list"

        private fun parseDateLong(string: String?): Long? {
            return try {
                SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", Locale.getDefault())
                    .parse(string ?: return null)?.time?.div(1000)
            } catch (_: Exception) {
                null
            }
        }

        private val kitsuStatusAsString = arrayOf("current", "completed", "on_hold", "dropped", "planned")

        private fun fromIntToAnimeStatus(inp: SyncWatchType): KitsuStatusType = when (inp) {
            SyncWatchType.NONE -> KitsuStatusType.None
            SyncWatchType.WATCHING -> KitsuStatusType.Watching
            SyncWatchType.COMPLETED -> KitsuStatusType.Completed
            SyncWatchType.ONHOLD -> KitsuStatusType.OnHold
            SyncWatchType.DROPPED -> KitsuStatusType.Dropped
            SyncWatchType.PLANTOWATCH -> KitsuStatusType.PlanToWatch
            SyncWatchType.REWATCHING -> KitsuStatusType.Watching
        }

        enum class KitsuStatusType(var value: Int, val stringRes: Int) {
            Watching(0, 1),
            Completed(1, 2),
            OnHold(2, 3),
            Dropped(3, 4),
            PlanToWatch(4, 5),
            None(-1, 6),
        }

        private fun convertToStatus(string: String): KitsuStatusType = when (string) {
            "current" -> KitsuStatusType.Watching
            "completed" -> KitsuStatusType.Completed
            "on_hold" -> KitsuStatusType.OnHold
            "dropped" -> KitsuStatusType.Dropped
            "planned" -> KitsuStatusType.PlanToWatch
            else -> KitsuStatusType.None
        }
    }
}

// Adapted from CloudStream's Kitsu GraphQL episode metadata helper (originally GPL-3.0 from Saikou).
object Kitsu {
    @JvmField
    val `$stable`: Int = 0

    private suspend fun getKitsuData(query: String): KitsuResponse {
        val headers = mapOf(
            "Content-Type" to "application/json",
            "Accept" to "application/json",
            "Connection" to "keep-alive",
            "DNT" to "1",
            "Origin" to "https://kitsu.io",
        )
        return app.post(
            "https://kitsu.io/api/graphql",
            headers = headers,
            data = mapOf("query" to query),
        ).parsed<KitsuResponse>()
    }

    internal val cache: MutableMap<Pair<String, String>, Map<Int, KitsuResponse.Node>> =
        ConcurrentHashMap()

    @Volatile
    var isEnabled: Boolean = true

    suspend fun getEpisodesDetails(
        malId: String?,
        anilistId: String?,
        isResponseRequired: Boolean = true,
    ): Map<Int, KitsuResponse.Node>? {
        if (!isResponseRequired && !isEnabled) return null
        if (anilistId != null) {
            try {
                val map = getKitsuEpisodesDetails(anilistId, "ANILIST_ANIME")
                if (!map.isNullOrEmpty()) return map
            } catch (e: Exception) {
                logError(e)
            }
        }
        if (malId != null) {
            try {
                val map = getKitsuEpisodesDetails(malId, "MYANIMELIST_ANIME")
                if (!map.isNullOrEmpty()) return map
            } catch (e: Exception) {
                logError(e)
            }
        }
        return null
    }

    @Throws(Exception::class)
    suspend fun getKitsuEpisodesDetails(id: String, site: String): Map<Int, KitsuResponse.Node>? {
        require(id.isNotBlank()) { "Blank id" }
        require(site.isNotBlank()) { "invalid site" }

        cache[id to site]?.let { return it }

        val query = """
query {
  lookupMapping(externalId: $id, externalSite: $site) {
    __typename
    ... on Anime {
      id
      episodes(first: 2000) {
        nodes {
          number
          titles { canonical }
          description
          thumbnail { original { url } }
        }
      }
    }
  }
}"""
        val result = getKitsuData(query)
        val map = (result.data?.lookupMapping?.episodes?.nodes ?: return null).mapNotNull { ep ->
            val num = ep?.num ?: return@mapNotNull null
            num to ep
        }.toMap()
        if (map.isNotEmpty()) {
            cache[id to site] = map
        }
        return map
    }

    data class KitsuResponse(
        @JsonProperty("data") val data: Data? = null,
    ) {
        data class Data(@JsonProperty("lookupMapping") val lookupMapping: LookupMapping? = null)

        data class LookupMapping(
            @JsonProperty("id") val id: String? = null,
            @JsonProperty("episodes") val episodes: Episodes? = null,
        )

        data class Episodes(@JsonProperty("nodes") val nodes: List<Node?>? = null)

        data class Node(
            @JsonProperty("number") val num: Int? = null,
            @JsonProperty("titles") val titles: Titles? = null,
            @JsonProperty("description") val description: Description? = null,
            @JsonProperty("thumbnail") val thumbnail: Thumbnail? = null,
        ) {
            companion object {
                @JvmField
                val `$stable`: Int = 0
            }
        }

        data class Description(@JsonProperty("en") val en: String? = null)
        data class Thumbnail(@JsonProperty("original") val original: Original? = null)
        data class Original(@JsonProperty("url") val url: String? = null)
        data class Titles(@JsonProperty("canonical") val canonical: String? = null)
    }
}
