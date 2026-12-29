package com.lagradost.runtime.loader.stubs

import com.lagradost.cloudstream3.network.PageResolveOutcome
import com.lagradost.cloudstream3.network.PageResolveSpec
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import okhttp3.Request
import java.io.File
import java.util.UUID

/**
 * Executes a `WebViewResolver` request by exchanging atomic files with the desktop app's
 * `cloudstream-verify` helper inside `<data>/sidecar/cloudflare`.
 *
 * The sidecar runs `requestCallBack` and `scriptCallback` locally in strict event order (`0, 1, 2…`)
 * so Android semantics ("callback returning true destroys the WebView") are preserved verbatim.
 */
object PageResolve {
    private const val POLL_MS = 50L
    /** Small grace beyond the request timeout so the helper can flush `resolveresult-<id>.txt`. */
    private const val HELPER_GRACE_MS = 3_000L
    /** How long a page may wait for a free browser window; past this most searches have ended without it. */
    private const val MAX_WAIT_MS = 30_000L

    /** Runs one resolve request against [dir] and cleans up all exchange files on exit. */
    suspend fun resolve(
        spec: PageResolveSpec,
        dir: File,
        requestCallBack: (Request) -> Boolean,
    ): PageResolveOutcome {
        val id = UUID.randomUUID().toString()
        val requestFile = File(dir, "resolve-$id.txt")
        val resultFile = File(dir, "resolveresult-$id.txt")
        val openFile = File(dir, "resolveopen-$id.txt")
        var fixedRequest: Request? = null
        val extraRequests = mutableListOf<Request>()
        var nextSeq = 0
        try {
            dir.mkdirs()
            writeAtomic(requestFile, PageResolveExchangeFormat.encodeRequest(id, spec))
            CloudflareSolver.log(
                "INFO",
                "webview resolve ${spec.request.method} ${spec.request.url.host} (id $id)",
            )
            // The plugin's time is for the page: until a window is free for it, the page only waits.
            var isOpen = false
            var deadline = System.currentTimeMillis() + MAX_WAIT_MS
            while (currentCoroutineContext().isActive && System.currentTimeMillis() < deadline) {
                if (!isOpen && openFile.isFile) {
                    isOpen = true
                    deadline = System.currentTimeMillis() + spec.timeoutMs.coerceAtLeast(1_000L) + HELPER_GRACE_MS
                }
                nextSeq = drainEvents(
                    dir,
                    id,
                    nextSeq,
                    spec.scriptCallback,
                    requestCallBack,
                    onFixed = { fixedRequest = it },
                    onExtra = { extraRequests.add(it) },
                )
                if (resultFile.isFile) {
                    nextSeq = drainEvents(
                        dir,
                        id,
                        nextSeq,
                        spec.scriptCallback,
                        requestCallBack,
                        onFixed = { fixedRequest = it },
                        onExtra = { extraRequests.add(it) },
                    )
                    val result = PageResolveExchangeFormat.decodeResult(resultFile.readText())
                    if (result.gone) {
                        CloudflareSolver.log("WARN", "webview resolve $id unavailable: ${result.reason ?: "gone"}")
                        return PageResolveOutcome(null, emptyList(), result.userAgent)
                    }
                    val finalFixed = fixedRequest ?: result.fixedRequest
                    return PageResolveOutcome(finalFixed, extraRequests.toList(), result.userAgent)
                }
                delay(POLL_MS)
            }
            val problem = if (isOpen) "timed out after ${spec.timeoutMs / 1000}s" else "found no free window"
            CloudflareSolver.log("WARN", "webview resolve $id $problem")
            return PageResolveOutcome(fixedRequest, extraRequests.toList(), null)
        } finally {
            cleanupExchangeFiles(dir, id, requestFile, resultFile, openFile)
        }
    }

    private fun drainEvents(
        dir: File,
        id: String,
        startSeq: Int,
        scriptCallback: ((String) -> Unit)?,
        requestCallBack: (Request) -> Boolean,
        onFixed: (Request) -> Unit,
        onExtra: (Request) -> Unit,
    ): Int {
        var seq = startSeq
        while (true) {
            val eventFile = File(dir, "resolveevent-$id-$seq.txt")
            if (!eventFile.isFile) break
            val text = runCatching { eventFile.readText() }.getOrNull() ?: break
            val stop = handleEvent(text, scriptCallback, requestCallBack, onFixed, onExtra)
            writeAtomic(
                File(dir, "resolvereply-$id-$seq.txt"),
                PageResolveExchangeFormat.encodeReply(stop),
            )
            seq += 1
        }
        return seq
    }

    private fun handleEvent(
        text: String,
        scriptCallback: ((String) -> Unit)?,
        requestCallBack: (Request) -> Boolean,
        onFixed: (Request) -> Unit,
        onExtra: (Request) -> Unit,
    ): Boolean {
        return when (val event = PageResolveExchangeFormat.decodeEvent(text)) {
            is PageResolveEvent.ScriptResult -> {
                runCatching { scriptCallback?.invoke(event.value) }
                false
            }
            is PageResolveEvent.MatchedRequest -> {
                val built = PageResolveExchangeFormat.buildOkHttpRequest(
                    event.method,
                    event.url,
                    event.headers,
                ) ?: return false
                if (event.matched == "intercept") {
                    onFixed(built)
                    runCatching { requestCallBack(built) }
                    true
                } else {
                    onExtra(built)
                    runCatching { requestCallBack(built) }.getOrDefault(false)
                }
            }
            null -> false
        }
    }

    private fun writeAtomic(target: File, content: String) {
        val pending = File(target.parentFile, "${target.nameWithoutExtension}.tmp")
        pending.writeText(content, Charsets.UTF_8)
        if (!pending.renameTo(target)) {
            // Fallback on Windows if rename collides; target is unique per id/seq.
            target.writeText(content, Charsets.UTF_8)
            pending.delete()
        }
    }

    private fun cleanupExchangeFiles(dir: File, id: String, vararg files: File) {
        files.forEach { file -> runCatching { file.delete() } }
        val eventPrefix = "resolveevent-$id-"
        val replyPrefix = "resolvereply-$id-"
        runCatching {
            dir.listFiles()?.forEach { file ->
                val name = file.name
                if (name.startsWith(eventPrefix) || name.startsWith(replyPrefix)) {
                    runCatching { file.delete() }
                }
            }
        }
    }
}
