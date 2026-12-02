package sidecar

import com.lagradost.cloudstream3.Score
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.subtitles.AbstractSubtitleEntities
import com.lagradost.cloudstream3.subtitles.SubtitleResource
import com.lagradost.cloudstream3.syncproviders.AccountManager
import com.lagradost.cloudstream3.syncproviders.AuthAPI
import com.lagradost.cloudstream3.syncproviders.AuthData
import com.lagradost.cloudstream3.syncproviders.AuthToken
import com.lagradost.cloudstream3.syncproviders.AuthUser
import com.lagradost.cloudstream3.syncproviders.SubtitleAPI
import com.lagradost.cloudstream3.syncproviders.SubtitleRepo
import com.lagradost.cloudstream3.syncproviders.SyncAPI
import com.lagradost.cloudstream3.syncproviders.SyncRepo
import com.lagradost.cloudstream3.syncproviders.providers.Addic7ed
import com.lagradost.cloudstream3.syncproviders.providers.AniListApi
import com.lagradost.cloudstream3.syncproviders.providers.Kitsu
import com.lagradost.cloudstream3.syncproviders.providers.KitsuApi
import com.lagradost.cloudstream3.syncproviders.providers.LocalList
import com.lagradost.cloudstream3.syncproviders.providers.MALApi
import com.lagradost.cloudstream3.syncproviders.providers.OpenSubtitlesApi
import com.lagradost.cloudstream3.syncproviders.providers.SimklApi
import com.lagradost.cloudstream3.syncproviders.providers.SubDlApi
import com.lagradost.cloudstream3.syncproviders.providers.SubSourceApi
import com.lagradost.cloudstream3.ui.SyncWatchType
import com.lagradost.cloudstream3.ui.WatchType
import com.lagradost.cloudstream3.ui.library.ListSorting
import com.lagradost.cloudstream3.ui.player.SubtitleOrigin
import com.lagradost.cloudstream3.utils.AppUtils.parseJson
import com.lagradost.cloudstream3.utils.txt
import kotlinx.coroutines.runBlocking
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.concurrent.thread
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class SyncProvidersCompatTest {
    @Test
    fun `WatchType and SyncWatchType match official enum values and fromInternalId`() {
        assertEquals(WatchType.WATCHING, WatchType.fromInternalId(0))
        assertEquals(WatchType.COMPLETED, WatchType.fromInternalId(1))
        assertEquals(WatchType.ONHOLD, WatchType.fromInternalId(2))
        assertEquals(WatchType.DROPPED, WatchType.fromInternalId(3))
        assertEquals(WatchType.PLANTOWATCH, WatchType.fromInternalId(4))
        assertEquals(WatchType.NONE, WatchType.fromInternalId(999))

        assertEquals(SyncWatchType.NONE, SyncWatchType.fromInternalId(-1))
        assertEquals(SyncWatchType.WATCHING, SyncWatchType.fromInternalId(0))
        assertEquals(SyncWatchType.REWATCHING, SyncWatchType.fromInternalId(5))
        assertEquals(SyncWatchType.NONE, SyncWatchType.fromInternalId(null))
    }

    @Test
    fun `AccountManager exposes official provider singletons, repos, constants, and never launches OAuth browser`() {
        assertEquals("com.lagradost.cloudstream3.syncproviders.providers.MALApi", AccountManager.malApi.javaClass.name)
        assertTrue(AccountManager.malApi is MALApi)
        assertTrue(AccountManager.kitsuApi is KitsuApi)
        assertTrue(AccountManager.aniListApi is AniListApi)
        assertTrue(AccountManager.simklApi is SimklApi)
        assertTrue(AccountManager.localListApi is LocalList)
        assertTrue(AccountManager.openSubtitlesApi is OpenSubtitlesApi)
        assertTrue(AccountManager.openSubtitlesApi is SubtitleAPI)
        assertTrue(AccountManager.addic7ed is Addic7ed)
        assertTrue(AccountManager.subDlApi is SubDlApi)
        assertTrue(AccountManager.subSourceApi is SubSourceApi)

        assertEquals(5, AccountManager.syncApis.size)
        assertEquals(4, AccountManager.subtitleProviders.size)
        assertEquals("cloudstreamapp", AccountManager.APP_STRING)
        assertEquals("1d 2h 3m", AccountManager.secondsToReadable(86400 + 7200 + 180, "Done"))
        assertEquals("Done", AccountManager.secondsToReadable(-60, "Done"))

        for (repo in AccountManager.allApis) {
            assertFalse(repo.openOAuth2Page(), "${repo.name} must never launch a browser on desktop")
        }
    }

    @Test
    fun `SyncAPI Page sorting and provider model JSON parsing match official shapes`() {
        val page = SyncAPI.Page(
            title = txt("Watching"),
            items = listOf(
                SyncAPI.LibraryItem(
                    name = "Zeta", url = "https://example.test/z", syncId = "2",
                    episodesCompleted = 1, episodesTotal = 12, personalRating = Score.from10(9),
                    lastUpdatedUnixTime = 100L, apiName = "AniList", type = TvType.Anime,
                    posterUrl = null, posterHeaders = null, quality = null, releaseDate = null,
                ),
                SyncAPI.LibraryItem(
                    name = "Alpha", url = "https://example.test/a", syncId = "1",
                    episodesCompleted = 2, episodesTotal = 12, personalRating = Score.from10(7),
                    lastUpdatedUnixTime = 200L, apiName = "AniList", type = TvType.Anime,
                    posterUrl = null, posterHeaders = null, quality = null, releaseDate = null,
                ),
            ),
        )
        page.sort(ListSorting.AlphabeticalA)
        assertEquals(listOf("Alpha", "Zeta"), page.items.map { it.name })
        page.sort(ListSorting.RatingHigh)
        assertEquals(listOf("Zeta", "Alpha"), page.items.map { it.name })
        page.sort(ListSorting.UpdatedNew)
        assertEquals(listOf("Alpha", "Zeta"), page.items.map { it.name })

        // Verify SimklApi helpers and JSON models
        val unix = SimklApi.getUnixTime("2024-01-15T12:00:00Z")
        assertNotNull(unix)
        assertEquals("2024-01-15T12:00:00Z", SimklApi.getDateTime(unix))
        val mediaObj = parseJson<SimklApi.Companion.MediaObject>(
            """{"title":"Sample Show","year":2024,"ids":{"simkl":123,"imdb":"tt1234567"},"status":"ended","type":"tv"}""",
        )
        assertTrue(mediaObj.hasEnded())
        assertEquals(123, mediaObj.ids?.simkl)

        // Verify MALApi & AniListApi status conversions
        assertEquals(MALApi.Companion.MalStatusType.Completed, MALApi.convertToStatus("completed"))
        assertEquals(AniListApi.Companion.AniListStatusType.Watching, AniListApi.convertAniListStringToStatus("CURRENT"))

        // Verify $stable fields exist on key classes
        for (cls in listOf(
            AuthAPI::class.java,
            AuthToken::class.java,
            AuthUser::class.java,
            AuthData::class.java,
            SyncAPI::class.java,
            SyncAPI.LibraryItem::class.java,
            SyncRepo::class.java,
            SubtitleAPI::class.java,
            SubtitleRepo::class.java,
            AccountManager::class.java,
            AniListApi::class.java,
            MALApi::class.java,
            SimklApi::class.java,
            KitsuApi::class.java,
            OpenSubtitlesApi::class.java,
            SubDlApi::class.java,
            SubSourceApi::class.java,
            Addic7ed::class.java,
            LocalList::class.java,
            AbstractSubtitleEntities.SubtitleEntity::class.java,
            SubtitleResource::class.java,
        )) {
            val field = cls.getField("\$stable")
            assertEquals(Int::class.javaPrimitiveType, field.type, "${cls.name} must expose public static int \$stable")
            assertTrue(field.getInt(null) >= 0, "${cls.name} \$stable must be non-negative")
        }
    }

    @Test
    fun `SubtitleResource rejects zip-slip paths and extracts normal subtitle archives inside cacheDir`() {
        val resource = SubtitleResource()
        resource.addUrl("https://example.test/sub.srt", "English")
        assertEquals(1, resource.getSubtitles().size)
        assertEquals(SubtitleOrigin.URL, resource.getSubtitles().first().origin)

        val evilZip = Files.createTempFile("evil-sub-", ".zip").toFile()
        val goodZip = Files.createTempFile("good-sub-", ".zip").toFile()
        try {
            ZipOutputStream(evilZip.outputStream()).use { zos ->
                zos.putNextEntry(ZipEntry("../../escape.srt"))
                zos.write("1\n00:00:01,000 --> 00:00:02,000\nhi\n".toByteArray())
                zos.closeEntry()
            }
            assertFailsWith<SecurityException>("zip-slip entry must be rejected") {
                resource.unzip(evilZip)
            }

            ZipOutputStream(goodZip.outputStream()).use { zos ->
                zos.putNextEntry(ZipEntry("subs/en.srt"))
                zos.write("1\n00:00:01,000 --> 00:00:02,000\nhello\n".toByteArray())
                zos.closeEntry()
            }
            val extracted = resource.unzip(goodZip)
            assertEquals(1, extracted.size)
            assertEquals("subs/en.srt", extracted.first().first)
            assertTrue(extracted.first().second.readText().contains("hello"))
            extracted.forEach { it.second.delete() }
        } finally {
            evilZip.delete()
            goodZip.delete()
        }
    }

    @Test
    fun `race concurrent Kitsu cache and AccountManager updates across 8 threads`() {
        val threads = 8
        val iterations = 60
        val start = CountDownLatch(1)
        val done = CountDownLatch(threads)
        val failure = AtomicReference<Throwable?>(null)

        try {
            for (t in 0 until threads) {
                thread(isDaemon = true) {
                    try {
                        start.await(5, TimeUnit.SECONDS)
                        for (i in 0 until iterations) {
                            val key = "id_${t}_$i" to "ANILIST_ANIME"
                            val node = Kitsu.KitsuResponse.Node(
                                num = i,
                                titles = Kitsu.KitsuResponse.Titles("Ep $i"),
                            )
                            Kitsu.cache[key] = mapOf(i to node)
                            val fetched = runBlocking { Kitsu.getKitsuEpisodesDetails(key.first, key.second) }
                            if (fetched?.get(i)?.titles?.canonical != "Ep $i") {
                                throw AssertionError("unexpected cached Kitsu node for $key: $fetched")
                            }

                            val prefix = "race_sync_$t"
                            AccountManager.cachedAccountIds[prefix] = i
                            if (AccountManager.cachedAccountIds[prefix] == null) {
                                throw AssertionError("missing cachedAccountIds entry for $prefix")
                            }
                        }
                    } catch (error: Throwable) {
                        failure.compareAndSet(null, error)
                    } finally {
                        done.countDown()
                    }
                }
            }

            start.countDown()
            assertTrue(done.await(15, TimeUnit.SECONDS))
            assertNull(failure.get(), "concurrent Kitsu/AccountManager failed: ${failure.get()}")
        } finally {
            Kitsu.cache.keys.filter { it.first.startsWith("id_") }.forEach { Kitsu.cache.remove(it) }
            for (t in 0 until threads) {
                AccountManager.cachedAccountIds.remove("race_sync_$t")
            }
        }
    }
}
