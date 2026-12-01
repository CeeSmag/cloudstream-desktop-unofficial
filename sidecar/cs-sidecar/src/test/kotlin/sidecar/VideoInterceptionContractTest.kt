package sidecar

import java.util.Base64
import kotlin.test.Test

/**
 * Pins the reply shapes of the video interception and verifier job RPCs so the sidecar and the
 * Rust gateway (`crates/extension_runtime/tests/t2_recorded_sidecar_replies.rs`) cannot drift.
 */
class VideoInterceptionContractTest {
    @Test
    fun `video interception replies match the contract file`() {
        val sample = mapOf(
            "opened" to OpenedInterceptor("vi-contract-1"),
            "head" to InterceptedResponseHead(
                status = 206,
                headers = listOf(
                    InterceptedHeader("Content-Type", "application/vnd.apple.mpegurl"),
                    InterceptedHeader("Content-Range", "bytes 0-15/16"),
                ),
                bodyId = "vb-contract-1",
            ),
            "chunk" to InterceptedBodyChunk(
                data = Base64.getEncoder().encodeToString("#EXTM3U\n".toByteArray(Charsets.UTF_8)),
                eof = false,
            ),
            "eofChunk" to InterceptedBodyChunk(data = "", eof = true),
            "verifier" to StartedVerifierJob("vj-contract-1"),
        )
        assertMatchesContract("video_interception_replies.json", sample)
    }
}
