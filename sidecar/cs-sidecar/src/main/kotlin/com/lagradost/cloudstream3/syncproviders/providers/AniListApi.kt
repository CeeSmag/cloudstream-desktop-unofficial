/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/syncproviders/providers/AniListApi.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Removed kotlinx.serialization annotations and Android R/BuildConfig references.
 * - Kept all official nested data models, companion helpers (getShowId, fromIntToAnimeStatus,
 *   convertAniListStringToStatus, AniListStatusType), and non-account public methods (search,
 *   load, getAllSeasons) routing network calls through the guarded shared `app` client.
 * - Preserved Compose $stable fields on all data classes plugins link against.
 */
package com.lagradost.cloudstream3.syncproviders.providers

import com.fasterxml.jackson.annotation.JsonProperty
import com.lagradost.cloudstream3.APIHolder
import com.lagradost.cloudstream3.Actor
import com.lagradost.cloudstream3.ActorData
import com.lagradost.cloudstream3.ActorRole
import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKey
import com.lagradost.cloudstream3.CloudStreamApp.Companion.setKey
import com.lagradost.cloudstream3.ErrorLoadingException
import com.lagradost.cloudstream3.NextAiring
import com.lagradost.cloudstream3.Score
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.mvvm.logError
import com.lagradost.cloudstream3.syncproviders.AuthData
import com.lagradost.cloudstream3.syncproviders.AuthLoginPage
import com.lagradost.cloudstream3.syncproviders.AuthToken
import com.lagradost.cloudstream3.syncproviders.AuthUser
import com.lagradost.cloudstream3.syncproviders.SyncAPI
import com.lagradost.cloudstream3.syncproviders.SyncIdName
import com.lagradost.cloudstream3.ui.SyncWatchType
import com.lagradost.cloudstream3.ui.library.ListSorting
import com.lagradost.cloudstream3.utils.AppUtils.parseJson
import com.lagradost.cloudstream3.utils.AppUtils.toJson
import com.lagradost.cloudstream3.utils.AppUtils.tryParseJson
import com.lagradost.cloudstream3.utils.DataStoreHelper.toYear
import com.lagradost.cloudstream3.utils.txt
import java.net.URLEncoder
import java.util.Locale

class AniListApi : SyncAPI() {
    override var name = "AniList"
    override val idPrefix = "anilist"

    private val key = ""
    override val redirectUrlIdentifier = "anilistlogin"
    override var requireLibraryRefresh = true
    override val hasOAuth2 = true
    override var mainUrl = "https://anilist.co"
    override val icon: Int = 0
    override val createAccountUrl = "$mainUrl/signup"
    override val syncIdName = SyncIdName.Anilist

    override fun loginRequest(): AuthLoginPage? = null

    override suspend fun login(redirectUrl: String, payload: String?): AuthToken? = null

    override suspend fun refreshToken(token: AuthToken): AuthToken? = super.refreshToken(token)

    override suspend fun user(token: AuthToken?): AuthUser? {
        val user = getUser(token ?: return null)
            ?: throw ErrorLoadingException("Unable to fetch user data")
        return AuthUser(id = user.id, name = user.name, profilePicture = user.picture)
    }

    override fun urlToId(url: String): String? =
        url.removePrefix("$mainUrl/anime/").removeSuffix("/")

    private fun getUrlFromId(id: Int): String = "$mainUrl/anime/$id"

    override suspend fun search(auth: AuthData?, query: String): List<SyncAPI.SyncSearchResult>? {
        val data = searchShows(query) ?: return null
        return data.data?.page?.media?.map {
            SyncAPI.SyncSearchResult(
                it.title.romaji ?: return null,
                this.name,
                it.id.toString(),
                getUrlFromId(it.id),
                it.bannerImage,
            )
        }
    }

    override suspend fun load(auth: AuthData?, id: String): SyncAPI.SyncResult? {
        val internalId = (Regex("anilist\\.co/anime/(\\d*)").find(id)?.groupValues?.getOrNull(1)
            ?: id).toIntOrNull() ?: throw ErrorLoadingException("Invalid internalId")
        val season = getSeason(internalId).data.media
        return SyncAPI.SyncResult(
            season.id.toString(),
            nextAiring = season.nextAiringEpisode?.let {
                NextAiring(
                    it.episode ?: return@let null,
                    (it.timeUntilAiring ?: return@let null) + APIHolder.unixTime,
                )
            },
            title = season.title?.userPreferred,
            synonyms = season.synonyms,
            isAdult = season.isAdult,
            totalEpisodes = season.episodes,
            synopsis = season.description,
            actors = season.characters?.edges?.mapNotNull { edge ->
                val node = edge.node ?: return@mapNotNull null
                ActorData(
                    actor = Actor(
                        name = node.name?.userPreferred ?: node.name?.full ?: node.name?.native
                            ?: return@mapNotNull null,
                        image = node.image?.large ?: node.image?.medium,
                    ),
                    role = when (edge.role) {
                        "MAIN" -> ActorRole.Main
                        "SUPPORTING" -> ActorRole.Supporting
                        "BACKGROUND" -> ActorRole.Background
                        else -> null
                    },
                    voiceActor = edge.voiceActors?.firstNotNullOfOrNull { staff ->
                        Actor(
                            name = staff.name?.userPreferred ?: staff.name?.full
                                ?: staff.name?.native ?: return@mapNotNull null,
                            image = staff.image?.large ?: staff.image?.medium,
                        )
                    },
                )
            },
            publicScore = Score.from100(season.averageScore),
            recommendations = season.recommendations?.edges?.mapNotNull { rec ->
                val recMedia = rec.node.mediaRecommendation
                SyncAPI.SyncSearchResult(
                    name = recMedia?.title?.userPreferred ?: return@mapNotNull null,
                    apiName = this.name,
                    syncId = recMedia.id?.toString() ?: return@mapNotNull null,
                    url = getUrlFromId(recMedia.id),
                    posterUrl = recMedia.coverImage?.extraLarge ?: recMedia.coverImage?.large
                        ?: recMedia.coverImage?.medium,
                )
            },
            trailers = when (season.trailer?.site?.lowercase()?.trim()) {
                "youtube" -> listOf("https://www.youtube.com/watch?v=${season.trailer.id}")
                else -> null
            },
        )
    }

    override suspend fun status(auth: AuthData?, id: String): SyncAPI.AbstractSyncStatus? {
        val internalId = id.toIntOrNull() ?: return null
        val data = getDataAboutId(auth ?: return null, internalId) ?: return null
        return SyncAPI.SyncStatus(
            score = Score.from100(data.score),
            watchedEpisodes = data.progress,
            status = SyncWatchType.fromInternalId(data.type?.value ?: return null),
            isFavorite = data.isFavourite,
            maxEpisodes = data.episodes,
        )
    }

    override suspend fun updateStatus(
        auth: AuthData?,
        id: String,
        newStatus: AbstractSyncStatus,
    ): Boolean {
        return postDataAboutId(
            auth ?: return false,
            id.toIntOrNull() ?: return false,
            fromIntToAnimeStatus(newStatus.status.internalId),
            newStatus.score,
            newStatus.watchedEpisodes,
        )
    }

    companion object {
        @JvmField
        val `$stable`: Int = 0

        const val MAX_STALE = 60 * 10
        private val aniListStatusString =
            arrayOf("CURRENT", "COMPLETED", "PAUSED", "DROPPED", "PLANNING", "REPEATING")

        const val ANILIST_CACHED_LIST: String = "anilist_cached_list"

        private fun fixName(name: String): String {
            return name.lowercase(Locale.ROOT).replace(" ", "")
                .replace("[^a-zA-Z0-9]".toRegex(), "")
        }

        private suspend fun searchShows(name: String): GetSearchRoot? {
            try {
                val query = """
                query (${"$"}id: Int, ${"$"}page: Int, ${"$"}search: String, ${"$"}type: MediaType) {
                    Page (page: ${"$"}page, perPage: 10) {
                        media (id: ${"$"}id, search: ${"$"}search, type: ${"$"}type) {
                            id
                            idMal
                            seasonYear
                            startDate { year month day }
                            title { romaji }
                            averageScore
                            meanScore
                            nextAiringEpisode { timeUntilAiring episode }
                            trailer { id site thumbnail }
                            bannerImage
                            recommendations {
                                nodes {
                                    id
                                    mediaRecommendation {
                                        id
                                        title { english romaji }
                                        idMal
                                        coverImage { medium large extraLarge }
                                        averageScore
                                    }
                                }
                            }
                            relations {
                                edges {
                                    id
                                    relationType(version: 2)
                                    node {
                                        format
                                        id
                                        idMal
                                        coverImage { medium large extraLarge }
                                        averageScore
                                        title { english romaji }
                                    }
                                }
                            }
                        }
                    }
                }
                """
                val data = mapOf(
                    "query" to query,
                    "variables" to Variables(search = name, page = 1, type = "ANIME").toJson(),
                )
                val res = app.post(
                    "https://graphql.anilist.co/",
                    data = data,
                    timeout = 5000,
                ).text.replace("\\", "")
                return parseJson<GetSearchRoot>(res)
            } catch (e: Exception) {
                logError(e)
            }
            return null
        }

        suspend fun getShowId(malId: String?, name: String, year: Int?): GetSearchMedia? {
            val blackList = listOf(
                "TV Dubbed",
                "(Dub)",
                "Subbed",
                "(TV)",
                "(Uncensored)",
                "(Censored)",
                "(\\d+)",
            )
            val blackListRegex = Regex(
                """ (${
                    blackList.joinToString(separator = "|").replace("(", "\\(").replace(")", "\\)")
                })""",
            )
            val shows = searchShows(name.replace(blackListRegex, ""))

            shows?.data?.page?.media?.find {
                (malId ?: "NONE") == it.idMal.toString()
            }?.let { return it }

            val filtered = shows?.data?.page?.media?.filter {
                year == null || (it.startDate?.year ?: year) == year
            }
            filtered?.forEach {
                it.title.romaji?.let { romaji ->
                    if (fixName(romaji) == fixName(name)) return it
                }
            }

            return filtered?.firstOrNull()
        }

        enum class AniListStatusType(var value: Int, val stringRes: Int) {
            Watching(0, 1),
            Completed(1, 2),
            Paused(2, 3),
            Dropped(3, 4),
            Planning(4, 5),
            ReWatching(5, 7),
            None(-1, 6),
        }

        fun fromIntToAnimeStatus(inp: Int): AniListStatusType = when (inp) {
            -1 -> AniListStatusType.None
            0 -> AniListStatusType.Watching
            1 -> AniListStatusType.Completed
            2 -> AniListStatusType.Paused
            3 -> AniListStatusType.Dropped
            4 -> AniListStatusType.Planning
            5 -> AniListStatusType.ReWatching
            else -> AniListStatusType.None
        }

        fun convertAniListStringToStatus(string: String): AniListStatusType =
            fromIntToAnimeStatus(aniListStatusString.indexOf(string))

        private suspend fun getSeason(id: Int): SeasonResponse {
            val q = """
               query (${'$'}id: Int = $id) {
                   Media (id: ${'$'}id, type: ANIME) {
                       id
                       idMal
                       coverImage { extraLarge large medium color }
                       title { romaji english native userPreferred }
                       duration
                       episodes
                       genres
                       synonyms
                       averageScore
                       isAdult
                       description(asHtml: false)
                       characters(sort: ROLE page: 1 perPage: 20) {
                           edges {
                               role
                               voiceActors {
                                   name { userPreferred full native }
                                   age
                                   image { large medium }
                               }
                               node {
                                   name { userPreferred full native }
                                   age
                                   image { large medium }
                               }
                           }
                       }
                       trailer { id site thumbnail }
                       relations {
                           edges {
                                id
                                relationType(version: 2)
                                node {
                                     id
                                     coverImage { extraLarge large medium color }
                                }
                           }
                       }
                       recommendations {
                           edges {
                               node {
                                   mediaRecommendation {
                                       id
                                       coverImage { extraLarge large medium color }
                                       title { romaji english native userPreferred }
                                   }
                               }
                           }
                       }
                       nextAiringEpisode { timeUntilAiring episode }
                       format
                   }
               }
            """
            val data = app.post(
                "https://graphql.anilist.co",
                data = mapOf("query" to q),
                cacheTime = 0,
            ).text
            return tryParseJson<SeasonResponse>(data) ?: throw ErrorLoadingException("Error parsing $data")
        }
    }

    private suspend fun getDataAboutId(auth: AuthData, id: Int): AniListTitleHolder? {
        val q = """query (${'$'}id: Int = $id) {
                Media (id: ${'$'}id, type: ANIME) {
                    id
                    episodes
                    isFavourite
                    mediaListEntry {
                        progress
                        status
                        score (format: POINT_100)
                    }
                    title { english romaji }
                }
            }"""
        val data = postApi(auth.token, q, true)
        val d = parseJson<GetDataRoot>(data ?: return null)
        val main = d.data?.media
        return if (main?.mediaListEntry != null) {
            AniListTitleHolder(
                title = main.title,
                id = id,
                isFavourite = main.isFavourite,
                progress = main.mediaListEntry.progress,
                episodes = main.episodes,
                score = main.mediaListEntry.score,
                type = fromIntToAnimeStatus(aniListStatusString.indexOf(main.mediaListEntry.status)),
            )
        } else {
            AniListTitleHolder(
                title = main?.title,
                id = id,
                isFavourite = main?.isFavourite,
                progress = 0,
                episodes = main?.episodes,
                score = 0,
                type = AniListStatusType.None,
            )
        }
    }

    private suspend fun postApi(token: AuthToken, q: String, cache: Boolean = false): String? {
        return app.post(
            "https://graphql.anilist.co/",
            headers = mapOf(
                "Authorization" to "Bearer ${token.accessToken ?: return null}",
                if (cache) "Cache-Control" to "max-stale=$MAX_STALE" else "Cache-Control" to "no-cache",
            ),
            cacheTime = 0,
            data = mapOf("query" to URLEncoder.encode(q, "UTF-8")),
            timeout = 5,
        ).text.replace("\\/", "/")
    }

    data class Variables(
        @JsonProperty("search") val search: String,
        @JsonProperty("page") val page: Int,
        @JsonProperty("type") val type: String,
    )

    data class MediaRecommendation(
        @JsonProperty("id") val id: Int,
        @JsonProperty("title") val title: Title?,
        @JsonProperty("idMal") val idMal: Int?,
        @JsonProperty("coverImage") val coverImage: CoverImage?,
        @JsonProperty("averageScore") val averageScore: Int?,
    )

    data class FullAnilistList(
        @JsonProperty("data") val data: Data?,
    )

    data class CompletedAt(
        @JsonProperty("year") val year: Int?,
        @JsonProperty("month") val month: Int?,
        @JsonProperty("day") val day: Int?,
    )

    data class StartedAt(
        @JsonProperty("year") val year: Int?,
        @JsonProperty("month") val month: Int?,
        @JsonProperty("day") val day: Int?,
    )

    data class Title(
        @JsonProperty("english") val english: String?,
        @JsonProperty("romaji") val romaji: String?,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class CoverImage(
        @JsonProperty("medium") val medium: String?,
        @JsonProperty("large") val large: String?,
        @JsonProperty("extraLarge") val extraLarge: String?,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class Media(
        @JsonProperty("id") val id: Int,
        @JsonProperty("idMal") val idMal: Int?,
        @JsonProperty("season") val season: String?,
        @JsonProperty("seasonYear") val seasonYear: Int?,
        @JsonProperty("format") val format: String?,
        @JsonProperty("episodes") val episodes: Int?,
        @JsonProperty("title") val title: Title,
        @JsonProperty("description") val description: String?,
        @JsonProperty("coverImage") val coverImage: CoverImage,
        @JsonProperty("synonyms") val synonyms: List<String>,
        @JsonProperty("nextAiringEpisode") val nextAiringEpisode: SeasonNextAiringEpisode?,
    )

    data class Entries(
        @JsonProperty("status") val status: String?,
        @JsonProperty("completedAt") val completedAt: CompletedAt?,
        @JsonProperty("startedAt") val startedAt: StartedAt?,
        @JsonProperty("updatedAt") val updatedAt: Int?,
        @JsonProperty("progress") val progress: Int,
        @JsonProperty("score") val score: Int,
        @JsonProperty("private") val private: Boolean,
        @JsonProperty("media") val media: Media,
    ) {
        fun toLibraryItem(): SyncAPI.LibraryItem {
            return SyncAPI.LibraryItem(
                this.media.title.english ?: this.media.title.romaji
                    ?: this.media.synonyms.firstOrNull()
                    ?: "",
                "https://anilist.co/anime/${this.media.id}/",
                this.media.id.toString(),
                this.progress,
                this.media.episodes,
                Score.from100(this.score),
                this.updatedAt?.toLong(),
                "AniList",
                TvType.Anime,
                this.media.coverImage.extraLarge ?: this.media.coverImage.large
                    ?: this.media.coverImage.medium,
                null,
                null,
                this.media.seasonYear?.toYear(),
                null,
                plot = this.media.description,
            )
        }
    }

    data class Lists(
        @JsonProperty("status") val status: String?,
        @JsonProperty("entries") val entries: List<Entries>,
    )

    data class MediaListCollection(
        @JsonProperty("lists") val lists: List<Lists>,
    )

    data class Data(
        @JsonProperty("MediaListCollection") val mediaListCollection: MediaListCollection,
    )

    private suspend fun getAniListAnimeListSmart(auth: AuthData): Array<Lists>? {
        return if (requireLibraryRefresh) {
            val list = getFullAniListList(auth)?.data?.mediaListCollection?.lists?.toTypedArray()
            if (list != null) {
                setKey(ANILIST_CACHED_LIST, auth.user.id.toString(), list)
            }
            list
        } else {
            getKey<Array<Lists>>(ANILIST_CACHED_LIST, auth.user.id.toString())
        }
    }

    override suspend fun library(auth: AuthData?): SyncAPI.LibraryMetadata? {
        val list = getAniListAnimeListSmart(auth ?: return null)?.groupBy {
            convertAniListStringToStatus(it.status ?: "").stringRes
        }?.mapValues { group ->
            group.value.flatMap { it.entries.map { entry -> entry.toLibraryItem() } }
        } ?: emptyMap()

        val baseMap = AniListStatusType.entries.filter { it.value >= 0 }.associate {
            it.stringRes to emptyList<SyncAPI.LibraryItem>()
        }

        return SyncAPI.LibraryMetadata(
            (baseMap + list).map { SyncAPI.LibraryList(txt(it.key), it.value) },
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

    private suspend fun getFullAniListList(auth: AuthData): FullAnilistList? {
        val userID = auth.user.id
        val query = """
                query (${'$'}userID: Int = $userID, ${'$'}MEDIA: MediaType = ANIME) {
                    MediaListCollection (userId: ${'$'}userID, type: ${'$'}MEDIA) {
                        lists {
                            status
                            entries {
                                status
                                completedAt { year month day }
                                startedAt { year month day }
                                updatedAt
                                progress
                                score (format: POINT_100)
                                private
                                media {
                                    id
                                    idMal
                                    season
                                    seasonYear
                                    format
                                    episodes
                                    chapters
                                    title { english romaji }
                                    coverImage { extraLarge large medium }
                                    synonyms
                                    nextAiringEpisode { timeUntilAiring episode }
                                }
                            }
                        }
                    }
                }
            """
        val text = postApi(auth.token, query)
        return tryParseJson<FullAnilistList>(text)
    }

    suspend fun toggleLike(auth: AuthData, id: Int): Boolean {
        val q = """mutation (${'$'}animeId: Int = $id) {
                ToggleFavourite (animeId: ${'$'}animeId) {
                    anime { nodes { id title { romaji } } }
                }
            }"""
        val data = postApi(auth.token, q)
        return data != ""
    }

    data class MediaListItemRoot(@JsonProperty("data") val data: MediaListItem? = null)
    data class MediaListItem(@JsonProperty("MediaList") val mediaList: MediaListId? = null)
    data class MediaListId(@JsonProperty("id") val id: Long? = null)

    private suspend fun postDataAboutId(
        auth: AuthData,
        id: Int,
        type: AniListStatusType,
        score: Score?,
        progress: Int?,
    ): Boolean {
        val userID = auth.user.id
        val q = if (type == AniListStatusType.None) {
            val idQuery = """
                query MediaList(${'$'}userId: Int = $userID, ${'$'}mediaId: Int = $id) {
                    MediaList(userId: ${'$'}userId, mediaId: ${'$'}mediaId) { id }
                }
            """
            val response = postApi(auth.token, idQuery)
            val listId = tryParseJson<MediaListItemRoot>(response)?.data?.mediaList?.id ?: return false
            """mutation(${'$'}id: Int = $listId) { DeleteMediaListEntry(id: ${'$'}id) { deleted } }"""
        } else {
            val variables = mutableListOf(
                "${'$'}id: Int = $id",
                "${'$'}status: MediaListStatus = ${aniListStatusString[maxOf(0, type.value)]}",
            )
            val arguments = mutableListOf("mediaId: ${'$'}id", "status: ${'$'}status")
            if (score != null) {
                variables += "${'$'}scoreRaw: Int = ${score.toInt(100)}"
                arguments += "scoreRaw: ${'$'}scoreRaw"
            }
            if (progress != null) {
                variables += "${'$'}progress: Int = $progress"
                arguments += "progress: ${'$'}progress"
            }
            """mutation (${variables.joinToString()}) {
                SaveMediaListEntry (${arguments.joinToString()}) { id status progress score }
            }"""
        }

        val data = postApi(auth.token, q)
        if (data.isNullOrBlank()) return false
        val errors = tryParseJson<GraphQLErrorRoot>(data)?.errors
        if (!errors.isNullOrEmpty()) {
            logError(ErrorLoadingException("AniList: ${errors.joinToString { it.message.toString() }}"))
            return false
        }
        return true
    }

    data class GraphQLError(@JsonProperty("message") val message: String?)
    data class GraphQLErrorRoot(@JsonProperty("errors") val errors: List<GraphQLError>?)

    private suspend fun getUser(token: AuthToken): AniListUser? {
        val q = """{ Viewer { id name avatar { large } favourites { anime { nodes { id } } } } }"""
        val data = postApi(token, q)
        if (data.isNullOrBlank()) return null
        val userData = parseJson<AniListRoot>(data)
        val u = userData.data?.viewer ?: return null
        return AniListUser(u.id, u.name, u.avatar?.large)
    }

    suspend fun getAllSeasons(id: Int): List<SeasonResponse?> {
        val seasons = mutableListOf<SeasonResponse?>()
        val visited = mutableSetOf<Int>()
        suspend fun getSeasonRecursive(currentId: Int) {
            if (!visited.add(currentId)) return
            val season = getSeason(currentId)
            seasons.add(season)
            if (season.data.media.format?.startsWith("TV") == true) {
                season.data.media.relations?.edges?.forEach {
                    if (it.node?.format != null && it.relationType == "SEQUEL" && it.node.format.startsWith("TV")) {
                        getSeasonRecursive(it.node.id)
                        return@forEach
                    }
                }
            }
        }
        getSeasonRecursive(id)
        return seasons.toList()
    }

    data class SeasonResponse(@JsonProperty("data") val data: SeasonData)
    data class SeasonData(@JsonProperty("Media") val media: SeasonMedia)

    data class RecommendedMedia(
        @JsonProperty("id") val id: Int?,
        @JsonProperty("title") val title: MediaTitle?,
        @JsonProperty("coverImage") val coverImage: MediaCoverImage?,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class CharacterMedia(
        @JsonProperty("id") val id: Int?,
        @JsonProperty("title") val title: MediaTitle?,
        @JsonProperty("coverImage") val coverImage: MediaCoverImage?,
    )

    data class SeasonMedia(
        @JsonProperty("id") val id: Int?,
        @JsonProperty("title") val title: MediaTitle?,
        @JsonProperty("idMal") val idMal: Int?,
        @JsonProperty("format") val format: String?,
        @JsonProperty("nextAiringEpisode") val nextAiringEpisode: SeasonNextAiringEpisode?,
        @JsonProperty("relations") val relations: SeasonEdges?,
        @JsonProperty("coverImage") val coverImage: MediaCoverImage?,
        @JsonProperty("duration") val duration: Int?,
        @JsonProperty("episodes") val episodes: Int?,
        @JsonProperty("genres") val genres: List<String>?,
        @JsonProperty("synonyms") val synonyms: List<String>?,
        @JsonProperty("averageScore") val averageScore: Int?,
        @JsonProperty("isAdult") val isAdult: Boolean?,
        @JsonProperty("trailer") val trailer: MediaTrailer?,
        @JsonProperty("description") val description: String?,
        @JsonProperty("characters") val characters: CharacterConnection?,
        @JsonProperty("recommendations") val recommendations: RecommendationConnection?,
    )

    data class RecommendationConnection(
        @JsonProperty("edges") val edges: List<RecommendationEdge> = emptyList(),
        @JsonProperty("nodes") val nodes: List<Recommendation> = emptyList(),
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class RecommendationEdge(
        @JsonProperty("node") val node: Recommendation,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class Recommendation(
        @JsonProperty("mediaRecommendation") val mediaRecommendation: RecommendedMedia?,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class CharacterName(
        @JsonProperty("name") val first: String?,
        @JsonProperty("middle") val middle: String?,
        @JsonProperty("last") val last: String?,
        @JsonProperty("full") val full: String?,
        @JsonProperty("native") val native: String?,
        @JsonProperty("alternative") val alternative: List<String>?,
        @JsonProperty("alternativeSpoiler") val alternativeSpoiler: List<String>?,
        @JsonProperty("userPreferred") val userPreferred: String?,
    )

    data class CharacterImage(
        @JsonProperty("large") val large: String?,
        @JsonProperty("medium") val medium: String?,
    )

    data class Character(
        @JsonProperty("name") val name: CharacterName?,
        @JsonProperty("age") val age: String?,
        @JsonProperty("image") val image: CharacterImage?,
    )

    data class CharacterEdge(
        @JsonProperty("id") val id: Int?,
        @JsonProperty("role") val role: String?,
        @JsonProperty("name") val name: String?,
        @JsonProperty("voiceActors") val voiceActors: List<Staff>?,
        @JsonProperty("favouriteOrder") val favouriteOrder: Int?,
        @JsonProperty("media") val media: List<CharacterMedia>?,
        @JsonProperty("node") val node: Character?,
    )

    data class StaffImage(
        @JsonProperty("large") val large: String?,
        @JsonProperty("medium") val medium: String?,
    )

    data class StaffName(
        @JsonProperty("name") val first: String?,
        @JsonProperty("middle") val middle: String?,
        @JsonProperty("last") val last: String?,
        @JsonProperty("full") val full: String?,
        @JsonProperty("native") val native: String?,
        @JsonProperty("alternative") val alternative: List<String>?,
        @JsonProperty("userPreferred") val userPreferred: String?,
    )

    data class Staff(
        @JsonProperty("image") val image: StaffImage?,
        @JsonProperty("name") val name: StaffName?,
        @JsonProperty("age") val age: Int?,
    )

    data class CharacterConnection(
        @JsonProperty("edges") val edges: List<CharacterEdge>?,
        @JsonProperty("nodes") val nodes: List<Character>?,
    )

    data class MediaTrailer(
        @JsonProperty("id") val id: String?,
        @JsonProperty("site") val site: String?,
        @JsonProperty("thumbnail") val thumbnail: String?,
    )

    data class MediaCoverImage(
        @JsonProperty("extraLarge") val extraLarge: String?,
        @JsonProperty("large") val large: String?,
        @JsonProperty("medium") val medium: String?,
        @JsonProperty("color") val color: String?,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class SeasonNextAiringEpisode(
        @JsonProperty("episode") val episode: Int?,
        @JsonProperty("timeUntilAiring") val timeUntilAiring: Int?,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class SeasonEdges(@JsonProperty("edges") val edges: List<SeasonEdge>?)

    data class SeasonEdge(
        @JsonProperty("id") val id: Int?,
        @JsonProperty("relationType") val relationType: String?,
        @JsonProperty("node") val node: SeasonNode?,
    )

    data class AniListFavoritesMediaConnection(@JsonProperty("nodes") val nodes: List<LikeNode>)
    data class AniListFavourites(@JsonProperty("anime") val anime: AniListFavoritesMediaConnection)

    data class MediaTitle(
        @JsonProperty("romaji") val romaji: String?,
        @JsonProperty("english") val english: String?,
        @JsonProperty("native") val native: String?,
        @JsonProperty("userPreferred") val userPreferred: String?,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class SeasonNode(
        @JsonProperty("id") val id: Int,
        @JsonProperty("format") val format: String?,
        @JsonProperty("title") val title: Title?,
        @JsonProperty("idMal") val idMal: Int?,
        @JsonProperty("coverImage") val coverImage: CoverImage?,
        @JsonProperty("averageScore") val averageScore: Int?,
    )

    data class AniListAvatar(@JsonProperty("large") val large: String?)

    data class AniListViewer(
        @JsonProperty("id") val id: Int,
        @JsonProperty("name") val name: String,
        @JsonProperty("avatar") val avatar: AniListAvatar?,
        @JsonProperty("favourites") val favourites: AniListFavourites?,
    )

    data class AniListData(@JsonProperty("Viewer") val viewer: AniListViewer?)
    data class AniListRoot(@JsonProperty("data") val data: AniListData?)

    data class AniListUser(
        @JsonProperty("id") val id: Int,
        @JsonProperty("name") val name: String,
        @JsonProperty("picture") val picture: String?,
    )

    data class LikeNode(@JsonProperty("id") val id: Int?)

    data class LikePageInfo(
        @JsonProperty("total") val total: Int?,
        @JsonProperty("currentPage") val currentPage: Int?,
        @JsonProperty("lastPage") val lastPage: Int?,
        @JsonProperty("perPage") val perPage: Int?,
        @JsonProperty("hasNextPage") val hasNextPage: Boolean?,
    ) {
        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    data class LikeAnime(
        @JsonProperty("nodes") val nodes: List<LikeNode>?,
        @JsonProperty("pageInfo") val pageInfo: LikePageInfo?,
    )

    data class LikeFavourites(@JsonProperty("anime") val anime: LikeAnime?)
    data class LikeViewer(@JsonProperty("favourites") val favourites: LikeFavourites?)
    data class LikeData(@JsonProperty("Viewer") val viewer: LikeViewer?)
    data class LikeRoot(@JsonProperty("data") val data: LikeData?)

    data class AniListTitleHolder(
        @JsonProperty("title") val title: Title?,
        @JsonProperty("isFavourite") val isFavourite: Boolean?,
        @JsonProperty("id") val id: Int?,
        @JsonProperty("progress") val progress: Int?,
        @JsonProperty("episodes") val episodes: Int?,
        @JsonProperty("score") val score: Int?,
        @JsonProperty("type") val type: AniListStatusType?,
    )

    data class GetDataMediaListEntry(
        @JsonProperty("progress") val progress: Int?,
        @JsonProperty("status") val status: String?,
        @JsonProperty("score") val score: Int?,
    )

    data class Nodes(
        @JsonProperty("id") val id: Int?,
        @JsonProperty("mediaRecommendation") val mediaRecommendation: MediaRecommendation?,
    )

    data class GetDataMedia(
        @JsonProperty("isFavourite") val isFavourite: Boolean?,
        @JsonProperty("episodes") val episodes: Int?,
        @JsonProperty("title") val title: Title?,
        @JsonProperty("mediaListEntry") val mediaListEntry: GetDataMediaListEntry?,
    )

    data class Recommendations(@JsonProperty("nodes") val nodes: List<Nodes>?)
    data class GetDataData(@JsonProperty("Media") val media: GetDataMedia?)
    data class GetDataRoot(@JsonProperty("data") val data: GetDataData?)
    data class GetSearchTitle(@JsonProperty("romaji") val romaji: String?)

    data class TrailerObject(
        @JsonProperty("id") val id: String?,
        @JsonProperty("thumbnail") val thumbnail: String?,
        @JsonProperty("site") val site: String?,
    )

    data class GetSearchMedia(
        @JsonProperty("id") val id: Int,
        @JsonProperty("idMal") val idMal: Int?,
        @JsonProperty("seasonYear") val seasonYear: Int?,
        @JsonProperty("title") val title: GetSearchTitle,
        @JsonProperty("startDate") val startDate: StartedAt?,
        @JsonProperty("averageScore") val averageScore: Int?,
        @JsonProperty("meanScore") val meanScore: Int?,
        @JsonProperty("bannerImage") val bannerImage: String?,
        @JsonProperty("trailer") val trailer: TrailerObject?,
        @JsonProperty("nextAiringEpisode") val nextAiringEpisode: SeasonNextAiringEpisode?,
        @JsonProperty("recommendations") val recommendations: Recommendations?,
        @JsonProperty("relations") val relations: SeasonEdges?,
    )

    data class GetSearchPage(@JsonProperty("Page") val page: GetSearchData?)
    data class GetSearchData(@JsonProperty("media") val media: List<GetSearchMedia>?)
    data class GetSearchRoot(@JsonProperty("data") val data: GetSearchPage?)
}
