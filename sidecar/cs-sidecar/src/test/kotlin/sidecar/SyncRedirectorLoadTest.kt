package sidecar

import com.lagradost.cloudstream3.APIHolder
import com.lagradost.cloudstream3.LoadResponse
import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.newAnimeLoadResponse
import com.lagradost.cloudstream3.syncproviders.SyncIdName
import java.util.concurrent.atomic.AtomicReference
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull

class SyncRedirectorLoadTest {
    @Test
    fun `load redirects AniList sync url via SyncRedirector when provider supports it`() {
        val seenUrl = AtomicReference<String>()
        val provider = object : MainAPI() {
            override var name = "SampleSyncAnimeTest"
            override var mainUrl = "https://anime.test"
            override val supportedSyncNames = setOf(SyncIdName.Anilist)

            override suspend fun getLoadUrl(name: SyncIdName, url: String): String? {
                return if (name == SyncIdName.Anilist && url.contains("113415")) {
                    "https://anime.test/watch/sorcery-s1"
                } else {
                    null
                }
            }

            override suspend fun load(url: String): LoadResponse {
                seenUrl.set(url)
                return newAnimeLoadResponse("Example Sorcery", url, TvType.Anime) {}
            }
        }

        APIHolder.allProviders.add(provider)
        try {
            val response = ProviderService().load(provider.name, "https://anilist.co/anime/113415")
            assertNotNull(response)
            assertEquals("https://anime.test/watch/sorcery-s1", seenUrl.get())
            assertEquals("https://anime.test/watch/sorcery-s1", response.url)
        } finally {
            APIHolder.allProviders.remove(provider)
        }
    }

    @Test
    fun `load passes non-sync url through unchanged`() {
        val seenUrl = AtomicReference<String>()
        val provider = object : MainAPI() {
            override var name = "SamplePlainLoadTest"
            override var mainUrl = "https://plain.test"

            override suspend fun load(url: String): LoadResponse {
                seenUrl.set(url)
                return newAnimeLoadResponse("Example Plain", url, TvType.Anime) {}
            }
        }

        APIHolder.allProviders.add(provider)
        try {
            val payload = """{"id":95479,"type":"tv"}"""
            val response = ProviderService().load(provider.name, payload)
            assertNotNull(response)
            assertEquals(payload, seenUrl.get())
        } finally {
            APIHolder.allProviders.remove(provider)
        }
    }
}
