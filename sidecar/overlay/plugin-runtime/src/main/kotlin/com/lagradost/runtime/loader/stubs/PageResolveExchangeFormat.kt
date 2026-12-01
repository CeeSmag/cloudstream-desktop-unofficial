package com.lagradost.runtime.loader.stubs

import com.lagradost.cloudstream3.network.PageResolveSpec
import com.lagradost.nicehttp.requestCreator
import okhttp3.Request
import java.util.Base64

/** One event pushed by the verify helper during a `WebViewResolver` run. */
sealed class PageResolveEvent {
    data class MatchedRequest(
        val matched: String,
        val url: String,
        val method: String,
        val headers: Map<String, String>,
    ) : PageResolveEvent()

    data class ScriptResult(val value: String) : PageResolveEvent()
}

/** Terminal answer written by the verify helper when a resolve finishes, times out, or fails. */
data class PageResolveResult(
    val ok: Boolean,
    val gone: Boolean,
    val reason: String?,
    val userAgent: String?,
    val fixedRequest: Request?,
)

/**
 * Plain-text `key=value` exchange format between the JVM sidecar and the desktop app's
 * `cloudstream-verify` helper for `WebViewResolver` (same atomic tmp+rename pattern as
 * [BrowserFetch] and [CloudflareExchangeFormat]).
 */
object PageResolveExchangeFormat {
    /** Encodes a `resolve-<id>.txt` request file. */
    fun encodeRequest(id: String, spec: PageResolveSpec): String {
        val req = spec.request
        val lines = mutableListOf(
            "id=$id",
            "url=${sanitizeLine(req.url.toString())}",
            "method=${sanitizeLine(req.method)}",
        )
        req.header("Referer")?.takeIf { it.isNotBlank() }?.let {
            lines += "referer=${sanitizeLine(it)}"
        }
        for (idx in 0 until req.headers.size) {
            val name = req.headers.name(idx)
            if (name.equals("Referer", ignoreCase = true)) continue
            lines += "header=${sanitizeLine(name)}: ${sanitizeLine(req.headers.value(idx))}"
        }
        lines += "interceptUrl=${encodeRegex(spec.interceptUrl)}"
        for (extra in spec.additionalUrls) {
            lines += "additionalUrl=${encodeRegex(extra)}"
        }
        spec.userAgent?.takeIf { it.isNotBlank() }?.let {
            lines += "userAgent=${sanitizeLine(it)}"
        }
        spec.script?.takeIf { it.isNotEmpty() }?.let {
            lines += "script=${Base64.getEncoder().encodeToString(it.toByteArray(Charsets.UTF_8))}"
        }
        lines += "timeoutMs=${spec.timeoutMs.coerceAtLeast(1_000L)}"
        return lines.joinToString("\n") + "\n"
    }

    /** Encodes a `resolvereply-<id>-<n>.txt` reply file (`continue` or `stop`). */
    fun encodeReply(stop: Boolean): String =
        if (stop) "action=stop\n" else "action=continue\n"

    /** Decodes a `resolveevent-<id>-<n>.txt` file written by the verify helper. */
    fun decodeEvent(text: String): PageResolveEvent? {
        val lines = text.lines()
        fun value(key: String) = lines.firstOrNull { it.startsWith("$key=") }?.removePrefix("$key=")?.trim()
        return when (value("kind")) {
            "request" -> {
                val url = value("url")?.takeIf { it.isNotBlank() } ?: return null
                val method = value("method")?.takeIf { it.isNotBlank() } ?: "GET"
                val matched = value("matched") ?: "additional"
                PageResolveEvent.MatchedRequest(matched, url, method, parseHeaders(lines))
            }
            "script" -> {
                val raw = value("value").orEmpty()
                val decoded = runCatching {
                    String(Base64.getDecoder().decode(raw), Charsets.UTF_8)
                }.getOrDefault("")
                PageResolveEvent.ScriptResult(decoded)
            }
            else -> null
        }
    }

    /** Decodes a `resolveresult-<id>.txt` file written by the verify helper. */
    fun decodeResult(text: String): PageResolveResult {
        val lines = text.lines()
        fun value(key: String) = lines.firstOrNull { it.startsWith("$key=") }?.removePrefix("$key=")?.trim()
        val ok = value("ok") == "true"
        val gone = value("gone") == "true"
        val reason = value("reason")?.takeIf { it.isNotBlank() }
        val userAgent = value("userAgent")?.takeIf { it.isNotBlank() }
        val url = value("url")?.takeIf { it.isNotBlank() }
        val method = value("method")?.takeIf { it.isNotBlank() } ?: "GET"
        val headers = parseHeaders(lines)
        val fixed = url?.let { buildOkHttpRequest(method, it, headers) }
        return PageResolveResult(ok, gone, reason, userAgent, fixed)
    }

    /** Safely rebuilds an OkHttp [Request]; returns null for non-http(s) or malformed URLs. */
    fun buildOkHttpRequest(method: String, url: String, headers: Map<String, String>): Request? =
        runCatching { requestCreator(method, url, headers = headers) }.getOrNull()

    /** Encodes a Kotlin [Regex] with Rust-compatible inline flags (`(?ims)`) when set. */
    fun encodeRegex(regex: Regex): String {
        val flags = buildString {
            if (RegexOption.IGNORE_CASE in regex.options) append('i')
            if (RegexOption.MULTILINE in regex.options) append('m')
            if (RegexOption.DOT_MATCHES_ALL in regex.options) append('s')
        }
        val pattern = sanitizeLine(regex.pattern)
        return if (flags.isEmpty()) pattern else "(?$flags)$pattern"
    }

    private fun parseHeaders(lines: List<String>): Map<String, String> {
        val headers = LinkedHashMap<String, String>()
        for (line in lines) {
            if (!line.startsWith("header=")) continue
            val pair = line.removePrefix("header=")
            val colon = pair.indexOf(':')
            if (colon <= 0) continue
            val name = pair.substring(0, colon).trim()
            val value = pair.substring(colon + 1).trim()
            if (name.isNotEmpty()) headers[name] = value
        }
        return headers
    }

    private fun sanitizeLine(raw: String): String =
        raw.replace('\r', ' ').replace('\n', ' ')
}
