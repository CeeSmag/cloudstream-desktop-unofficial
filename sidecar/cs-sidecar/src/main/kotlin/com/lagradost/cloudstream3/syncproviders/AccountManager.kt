/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/syncproviders/AccountManager.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Uses ConcurrentHashMap for cachedAccounts and cachedAccountIds so concurrent access from
 *   multiple plugin/worker threads is race-free.
 * - Keeps @JvmStatic on primary API singletons (malApi, aniListApi, simklApi, kitsuApi, etc.)
 *   for compatibility with plugins and ExtensionCompatibilityTest reflection checks.
 * - Omits Android-only AnimeSkipAuth UI/player skip provider.
 */
package com.lagradost.cloudstream3.syncproviders

import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKey
import com.lagradost.cloudstream3.CloudStreamApp.Companion.setKey
import com.lagradost.cloudstream3.LoadResponse
import com.lagradost.cloudstream3.syncproviders.providers.Addic7ed
import com.lagradost.cloudstream3.syncproviders.providers.AniListApi
import com.lagradost.cloudstream3.syncproviders.providers.KitsuApi
import com.lagradost.cloudstream3.syncproviders.providers.LocalList
import com.lagradost.cloudstream3.syncproviders.providers.MALApi
import com.lagradost.cloudstream3.syncproviders.providers.OpenSubtitlesApi
import com.lagradost.cloudstream3.syncproviders.providers.SimklApi
import com.lagradost.cloudstream3.syncproviders.providers.SubDlApi
import com.lagradost.cloudstream3.syncproviders.providers.SubSourceApi
import com.lagradost.cloudstream3.utils.DataStoreHelper
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit

abstract class AccountManager {
    companion object {
        @JvmField
        val `$stable`: Int = 0

        const val NONE_ID: Int = -1

        @JvmStatic
        val malApi = MALApi()

        @JvmStatic
        val kitsuApi = KitsuApi()

        @JvmStatic
        val aniListApi = AniListApi()

        @JvmStatic
        val simklApi = SimklApi()

        @JvmStatic
        val localListApi = LocalList()

        @JvmStatic
        val openSubtitlesApi = OpenSubtitlesApi()

        @JvmStatic
        val addic7ed = Addic7ed()

        @JvmStatic
        val subDlApi = SubDlApi()

        @JvmStatic
        val subSourceApi = SubSourceApi()

        var cachedAccounts: MutableMap<String, Array<AuthData>> = ConcurrentHashMap()
        var cachedAccountIds: MutableMap<String, Int> = ConcurrentHashMap()

        const val ACCOUNT_TOKEN = "auth_tokens"
        const val ACCOUNT_IDS = "auth_ids"

        fun accounts(prefix: String): Array<AuthData> {
            require(prefix != "NONE")
            return getKey<Array<AuthData>>(
                ACCOUNT_TOKEN,
                "$prefix/${DataStoreHelper.currentAccount}",
            ) ?: arrayOf()
        }

        fun updateAccounts(prefix: String, array: Array<AuthData>) {
            require(prefix != "NONE")
            setKey(ACCOUNT_TOKEN, "$prefix/${DataStoreHelper.currentAccount}", array)
            cachedAccounts[prefix] = array
        }

        fun updateAccountsId(prefix: String, id: Int) {
            require(prefix != "NONE")
            setKey(ACCOUNT_IDS, "$prefix/${DataStoreHelper.currentAccount}", id)
            cachedAccountIds[prefix] = id
        }

        val allApis: Array<AuthRepo> = arrayOf(
            SyncRepo(malApi),
            SyncRepo(kitsuApi),
            SyncRepo(aniListApi),
            SyncRepo(simklApi),
            SyncRepo(localListApi),
            SubtitleRepo(openSubtitlesApi),
            SubtitleRepo(addic7ed),
            SubtitleRepo(subDlApi),
            SubtitleRepo(subSourceApi),
        )

        fun updateAccountIds() {
            for (api in allApis) {
                cachedAccountIds[api.idPrefix] = getKey<Int>(
                    ACCOUNT_IDS,
                    "${api.idPrefix}/${DataStoreHelper.currentAccount}",
                    NONE_ID,
                ) ?: NONE_ID
            }
        }

        init {
            for (api in allApis) {
                cachedAccounts[api.idPrefix] = accounts(api.idPrefix)
                cachedAccountIds[api.idPrefix] = getKey<Int>(
                    ACCOUNT_IDS,
                    "${api.idPrefix}/${DataStoreHelper.currentAccount}",
                    NONE_ID,
                ) ?: NONE_ID
            }
        }

        fun initMainAPI() {
            LoadResponse.malIdPrefix = malApi.idPrefix
            LoadResponse.kitsuIdPrefix = kitsuApi.idPrefix
            LoadResponse.aniListIdPrefix = aniListApi.idPrefix
            LoadResponse.simklIdPrefix = simklApi.idPrefix
        }

        val subtitleProviders: Array<SubtitleRepo> = arrayOf(
            SubtitleRepo(openSubtitlesApi),
            SubtitleRepo(addic7ed),
            SubtitleRepo(subDlApi),
            SubtitleRepo(subSourceApi),
        )

        val syncApis: Array<SyncRepo> = arrayOf(
            SyncRepo(malApi),
            SyncRepo(kitsuApi),
            SyncRepo(aniListApi),
            SyncRepo(simklApi),
            SyncRepo(localListApi),
        )

        const val APP_STRING = "cloudstreamapp"
        const val APP_STRING_REPO = "cloudstreamrepo"
        const val APP_STRING_PLAYER = "cloudstreamplayer"
        const val APP_STRING_SEARCH = "cloudstreamsearch"
        const val APP_STRING_RESUME_WATCHING = "cloudstreamcontinuewatching"
        const val APP_STRING_SHARE = "csshare"

        fun secondsToReadable(seconds: Int, completedValue: String): String {
            var secondsLong = seconds.toLong()
            val days = TimeUnit.SECONDS.toDays(secondsLong)
            secondsLong -= TimeUnit.DAYS.toSeconds(days)

            val hours = TimeUnit.SECONDS.toHours(secondsLong)
            secondsLong -= TimeUnit.HOURS.toSeconds(hours)

            val minutes = TimeUnit.SECONDS.toMinutes(secondsLong)
            if (minutes < 0) {
                return completedValue
            }
            return "${if (days != 0L) "${days}d " else ""}${if (hours != 0L) "${hours}h " else ""}${minutes}m"
        }
    }
}
