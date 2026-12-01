/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/syncproviders/SubtitleRepo.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 */
package com.lagradost.cloudstream3.syncproviders

import com.lagradost.cloudstream3.APIHolder.unixTime
import com.lagradost.cloudstream3.subtitles.AbstractSubtitleEntities.SubtitleEntity
import com.lagradost.cloudstream3.subtitles.AbstractSubtitleEntities.SubtitleSearch
import com.lagradost.cloudstream3.subtitles.SubtitleResource
import com.lagradost.cloudstream3.utils.Coroutines.atomicListOf

/** Stateless safe abstraction of SubtitleAPI */
class SubtitleRepo(override val api: SubtitleAPI) : AuthRepo(api) {
    companion object {
        @JvmField
        val `$stable`: Int = 0

        data class SavedSearchResponse(
            val unixTime: Long,
            val response: List<SubtitleEntity>,
            val query: SubtitleSearch,
            val idPrefix: String,
        )

        data class SavedResourceResponse(
            val unixTime: Long,
            val response: SubtitleResource,
            val query: SubtitleEntity,
        )

        private val searchCache = atomicListOf<SavedSearchResponse>()
        private var searchCacheIndex: Int = 0
        private val resourceCache = atomicListOf<SavedResourceResponse>()
        private var resourceCacheIndex: Int = 0
        const val CACHE_SIZE = 20
    }

    suspend fun resource(data: SubtitleEntity): Result<SubtitleResource> = runCatching {
        val cached = resourceCache.withLock {
            var found: SubtitleResource? = null
            for (item in resourceCache) {
                if (item.query == data && (unixTime - item.unixTime) < 60 * 20) {
                    found = item.response
                    break
                }
            }
            found
        }
        if (cached != null) return@runCatching cached

        val returnValue = api.resource(freshAuth(), data)
        resourceCache.withLock {
            val add = SavedResourceResponse(unixTime, returnValue, data)
            if (resourceCache.size >= CACHE_SIZE) {
                resourceCache[resourceCacheIndex] = add
                resourceCacheIndex = (resourceCacheIndex + 1) % CACHE_SIZE
            } else {
                resourceCache.add(add)
            }
        }
        returnValue
    }

    suspend fun search(query: SubtitleSearch): Result<List<SubtitleEntity>> = runCatching {
        val cached = searchCache.withLock {
            var found: List<SubtitleEntity>? = null
            for (item in searchCache) {
                if (item.idPrefix == idPrefix && item.query == query && (unixTime - item.unixTime) < 60 * 120) {
                    found = item.response
                    break
                }
            }
            found
        }

        if (cached != null) return@runCatching cached
        val returnValue = api.search(freshAuth(), query) ?: emptyList()

        if (returnValue.isNotEmpty()) {
            val add = SavedSearchResponse(unixTime, returnValue, query, idPrefix)
            searchCache.withLock {
                if (searchCache.size >= CACHE_SIZE) {
                    searchCache[searchCacheIndex] = add
                    searchCacheIndex = (searchCacheIndex + 1) % CACHE_SIZE
                } else {
                    searchCache.add(add)
                }
            }
        }
        returnValue
    }
}
