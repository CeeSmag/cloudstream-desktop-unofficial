package sidecar

import com.lagradost.cloudstream3.SubtitleFile
import com.lagradost.cloudstream3.newAudioFile
import com.lagradost.cloudstream3.utils.ExtractorLinkType
import com.lagradost.cloudstream3.utils.newExtractorLink
import kotlinx.coroutines.runBlocking
import kotlin.test.Test

/**
 * Pins the shape of a stream the app reads (see [LoadReplyContractTest] for how the contract
 * files are shared with the Rust tests).
 */
class LinkReplyContractTest {
    @Test
    fun `a video-only stream with separate audio files matches the contract file`() = runBlocking {
        val link = newExtractorLink(
            source = "SampleCine",
            name = "SampleCine 1080p",
            url = "https://cdn.samplecine.example/video-only.mp4",
            type = ExtractorLinkType.VIDEO,
        ) {
            referer = "https://samplecine.example/"
            quality = 1080
            headers = mapOf("X-Video" to "v")
            audioTracks = listOf(
                newAudioFile("https://cdn.samplecine.example/audio-en.m4a") {
                    headers = mapOf("X-Audio" to "a")
                },
                newAudioFile("https://cdn.samplecine.example/audio-ja.m4a"),
            )
        }
        assertMatchesContract("link_with_audio_tracks.json", PlayableLinks(true, listOf(link), emptyList<SubtitleFile>()))
    }
}
