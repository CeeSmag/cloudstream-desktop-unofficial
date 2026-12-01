package sidecar

import com.fasterxml.jackson.databind.JsonNode
import com.lagradost.cloudstream3.DubStatus
import com.lagradost.cloudstream3.Episode
import com.lagradost.cloudstream3.LoadResponse.Companion.addTrailer
import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.NextAiring
import com.lagradost.cloudstream3.Score
import com.lagradost.cloudstream3.SeasonData
import com.lagradost.cloudstream3.ShowStatus
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.addDub
import com.lagradost.cloudstream3.addEpisodes
import com.lagradost.cloudstream3.addSeasonNames
import com.lagradost.cloudstream3.addSub
import com.lagradost.cloudstream3.newAnimeLoadResponse
import com.lagradost.cloudstream3.newAnimeSearchResponse
import com.lagradost.cloudstream3.newEpisode
import com.lagradost.cloudstream3.newMovieSearchResponse
import kotlinx.coroutines.runBlocking
import kotlin.test.Test
import kotlin.test.assertEquals

/**
 * The reply shapes the app reads, pinned on both sides of the protocol: each test builds a reply
 * with the library's own builders, writes it with the sidecar's [replyMapper], and compares it
 * with a file in `src/test/resources/contract/`. The Rust gateway tests decode the same files
 * (`crates/extension_runtime/tests/t2_recorded_sidecar_replies.rs`), so a change on either side that the
 * other cannot read fails a test.
 */
class LoadReplyContractTest {
    private val provider = object : MainAPI() {
        override var name = "SampleCine"
        override var mainUrl = "https://samplecine.example"
    }

    private fun episode(data: String, number: Int, dateMs: Long?): Episode =
        provider.newEpisode(
            data,
            initializer = {
                season = 1
                episode = number
                name = "Episode $number"
                score = Score.from10(8)
                date = dateMs
                runTime = 24
            },
            fix = false,
        )

    @Test
    fun `an anime with both language groups and every title-page extra matches the contract file`() = runBlocking {
        val response = provider.newAnimeLoadResponse("Sample Show", "https://samplecine.example/show", TvType.Anime) {
            addEpisodes(DubStatus.Subbed, listOf(episode("sub-1", 1, 1687150800000L), episode("sub-2", 2, null)))
            addEpisodes(DubStatus.Dubbed, listOf(episode("dub-1", 1, 1687150800000L)))
            showStatus = ShowStatus.Ongoing
            nextAiring = NextAiring(episode = 3, unixTime = 1767225600L, season = 1)
            addSeasonNames(listOf(SeasonData(season = 1, name = "Arc One")))
            contentRating = "TV-14"
            logoUrl = "https://img.samplecine.example/logo.png"
            posterHeaders = mapOf("Referer" to "https://samplecine.example/")
            score = Score.from10(7.5)
            addTrailer("https://video.samplecine.example/trailer", referer = "https://samplecine.example/")
            recommendations = listOf(
                provider.newMovieSearchResponse("Other Film", "https://samplecine.example/other", TvType.Movie, fix = false),
            )
        }
        assertMatchesContract("load_anime_dub_sub.json", response)
    }

    @Test
    fun `an anime search page with dub and sub episode counts matches the contract file`() {
        val item = provider.newAnimeSearchResponse(
            "Sample Show",
            "https://samplecine.example/show",
            TvType.Anime,
            fix = false,
        ) {
            addSub(12)
            addDub(8)
        }
        assertMatchesContract("search_anime_dub_sub.json", SearchPage(listOf(item), hasNext = true))
    }
}

/** Fails unless [reply], written as the sidecar writes replies, equals the contract file [name]. */
internal fun assertMatchesContract(name: String, reply: Any) {
    val actual: JsonNode = replyMapper.readTree(replyMapper.writeValueAsString(reply))
    val text = requireNotNull(LoadReplyContractTest::class.java.getResource("/contract/$name")) {
        "contract file $name is missing"
    }.readText()
    val expected: JsonNode = replyMapper.readTree(text)
    assertEquals(
        expected,
        actual,
        "the reply differs from contract/$name; the sidecar now writes:\n" +
            replyMapper.writerWithDefaultPrettyPrinter().writeValueAsString(actual),
    )
}
