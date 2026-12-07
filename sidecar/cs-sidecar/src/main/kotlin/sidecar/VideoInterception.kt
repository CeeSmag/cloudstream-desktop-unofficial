package sidecar

import com.fasterxml.jackson.databind.JsonNode
import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.newAudioFile
import com.lagradost.cloudstream3.utils.ExtractorLink
import com.lagradost.cloudstream3.utils.ExtractorLinkType
import com.lagradost.cloudstream3.utils.newDrmExtractorLink
import com.lagradost.cloudstream3.utils.newExtractorLink
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import okhttp3.Dns
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.InputStream
import java.net.Inet4Address
import java.util.Base64
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** Standard W3C ClearKey DRM system UUID (matches `CLEARKEY_DRM_UUID` in library). */
private val CLEARKEY_JAVA_UUID: UUID = UUID.fromString("e2719d58-a985-b3c9-781a-b030af78d30e")

/** Maximum raw bytes returned by a single `read_body` RPC call (encoded as Base64 on the wire). */
internal const val MAX_BODY_CHUNK_BYTES = 512 * 1024

/** Abandoned video interceptors are closed and forgotten after this many idle milliseconds. */
internal const val IDLE_INTERCEPTOR_MS = 10 * 60 * 1000L

/** Abandoned response bodies are closed and forgotten after this many idle milliseconds. */
internal const val IDLE_BODY_MS = 2 * 60 * 1000L

/** Internal owner tag for provider-agnostic browser-TLS clients. */
private const val DIRECT_TLS_OWNER = "__direct_tls__"

/**
 * Wraps [delegate] so IPv4 addresses are tried before IPv6 while keeping every check of [delegate]
 * (including SSRF `GuardedResolver`) intact. IPv6-only hosts still return their IPv6 addresses.
 */
internal fun ipv4PreferredDns(delegate: Dns): Dns = Dns { hostname ->
    val resolved = delegate.lookup(hostname)
    val (v4, other) = resolved.partition { it is Inet4Address }
    if (v4.isEmpty() || other.isEmpty()) resolved else v4 + other
}

/** Handle returned by `open_video_interceptor` when a provider returns an OkHttp interceptor. */
data class OpenedInterceptor(val id: String)

/** One HTTP header pair in an intercepted response head (preserves duplicate header names). */
data class InterceptedHeader(val name: String, val value: String)

/** Response status, headers, and streaming body handle returned by `intercepted_fetch`. */
data class InterceptedResponseHead(
    val status: Int,
    val headers: List<InterceptedHeader>,
    val bodyId: String,
)

/** One Base64-encoded chunk read from an open intercepted response body. */
data class InterceptedBodyChunk(val data: String, val eof: Boolean)

/** Handle returned by `start_verifier_job` when a provider's verifier coroutine is launched. */
data class StartedVerifierJob(val id: String)

private class InterceptorSession(
    val id: String,
    val providerName: String,
    val client: OkHttpClient,
    @Volatile var lastUsedMs: Long,
)

private class OpenBody(
    val id: String,
    val interceptorId: String,
    val response: Response,
    val stream: InputStream,
    @Volatile var lastUsedMs: Long,
) {
    @Volatile var closed = false
}

private class VerifierEntry(
    val id: String,
    val providerName: String,
    val job: Job,
)

/**
 * Runs provider `MainAPI.getVideoInterceptor` OkHttp interceptors and `MainAPI.extractorVerifierJob`
 * keep-alive coroutines inside the plugin's JVM, keyed by opaque handle ids.
 */
internal class VideoInterception(
    private val findProvider: (String) -> MainAPI?,
    private val baseClient: () -> OkHttpClient = { app.baseClient },
    private val clock: () -> Long = System::currentTimeMillis,
    private val idleInterceptorMs: Long = IDLE_INTERCEPTOR_MS,
    private val idleBodyMs: Long = IDLE_BODY_MS,
) {
    private val interceptors = ConcurrentHashMap<String, InterceptorSession>()
    private val bodies = ConcurrentHashMap<String, OpenBody>()
    private val verifierJobs = ConcurrentHashMap<String, VerifierEntry>()
    private val verifierScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** Asks the link's provider for a video interceptor; returns null if none applies. */
    fun openVideoInterceptor(linkNode: JsonNode): OpenedInterceptor? {
        sweepIdle()
        val link = rebuildExtractorLink(linkNode)
        val provider = findProvider(link.source) ?: return null
        val interceptor = provider.getVideoInterceptor(link) ?: return null
        val client = baseClient()
            .newBuilder()
            .addInterceptor(interceptor)
            // Redirects are followed by stream_proxy::origin_fetch so scheme and header-scope
            // policies stay enforced on every hop while still running this interceptor per hop.
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
        val id = "vi-${UUID.randomUUID()}"
        interceptors[id] = InterceptorSession(id, provider.name, client, clock())
        SidecarLog.debug { "opened video interceptor $id for provider=${provider.name}" }
        return OpenedInterceptor(id)
    }

    /**
     * Opens a provider-agnostic streaming HTTP client backed by [baseClient] (Conscrypt/OkHttp)
     * with IPv4-first DNS ordering and redirects disabled (the Rust proxy follows redirects).
     */
    fun openDirectTlsClient(): OpenedInterceptor {
        sweepIdle()
        val base = baseClient()
        val client = base
            .newBuilder()
            .dns(ipv4PreferredDns(base.dns))
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
        val id = "tls-${UUID.randomUUID()}"
        interceptors[id] = InterceptorSession(id, DIRECT_TLS_OWNER, client, clock())
        SidecarLog.debug { "opened direct tls client $id" }
        return OpenedInterceptor(id)
    }

    /** Executes one GET request through an open interceptor and returns a readable body handle. */
    fun interceptedFetch(
        id: String,
        url: String,
        headers: List<Pair<String, String>>,
        range: String?,
    ): InterceptedResponseHead {
        sweepIdle()
        val session = interceptors[id] ?: error("unknown video interceptor: $id")
        session.lastUsedMs = clock()
        val builder = Request.Builder().url(url).get()
        for ((name, value) in headers) {
            if (name.isNotBlank()) builder.addHeader(name, value)
        }
        if (!range.isNullOrBlank()) {
            builder.header("Range", range)
        }
        val response = session.client.newCall(builder.build()).execute()
        val bodyId = "vb-${UUID.randomUUID()}"
        val openBody = OpenBody(bodyId, id, response, response.body.byteStream(), clock())
        bodies[bodyId] = openBody
        // If the interceptor closed concurrently while execute() ran, do not leak the body.
        if (!interceptors.containsKey(id)) {
            closeBody(bodyId)
            error("video interceptor closed during fetch: $id")
        }
        val responseHeaders = (0 until response.headers.size).map { idx ->
            InterceptedHeader(response.headers.name(idx), response.headers.value(idx))
        }
        return InterceptedResponseHead(response.code, responseHeaders, bodyId)
    }

    /** Reads up to `min(max, MAX_BODY_CHUNK_BYTES)` bytes from an open body as Base64. */
    fun readBody(bodyId: String, max: Int): InterceptedBodyChunk {
        val openBody = bodies[bodyId] ?: error("unknown intercepted body: $bodyId")
        val now = clock()
        openBody.lastUsedMs = now
        interceptors[openBody.interceptorId]?.let { it.lastUsedMs = now }
        val limit = max.coerceIn(1, MAX_BODY_CHUNK_BYTES)
        synchronized(openBody) {
            if (openBody.closed) error("intercepted body closed: $bodyId")
            val buffer = ByteArray(limit)
            val read = openBody.stream.read(buffer, 0, limit)
            if (read < 0) {
                closeOpenBodyLocked(openBody)
                return InterceptedBodyChunk("", eof = true)
            }
            val slice = if (read == buffer.size) buffer else buffer.copyOf(read)
            return InterceptedBodyChunk(Base64.getEncoder().encodeToString(slice), eof = false)
        }
    }

    /** Closes an open response body; idempotent. */
    fun closeBody(bodyId: String) {
        val openBody = bodies.remove(bodyId) ?: return
        synchronized(openBody) { closeOpenBodyLocked(openBody) }
    }

    /** Closes an open video interceptor and all of its open response bodies; idempotent. */
    fun closeVideoInterceptor(id: String) {
        val removed = interceptors.remove(id)
        for (entry in bodies.values) {
            if (entry.interceptorId == id) closeBody(entry.id)
        }
        if (removed != null) {
            SidecarLog.debug { "closed video interceptor $id for provider=${removed.providerName}" }
        }
    }

    /** Starts `MainAPI.extractorVerifierJob(extractorData)` when `extractorData != null`. */
    fun startVerifierJob(linkNode: JsonNode): StartedVerifierJob? {
        sweepIdle()
        val dataNode = linkNode["extractorData"]
        if (dataNode == null || dataNode.isNull) return null
        val extractorData = dataNode.asText()
        val source = linkNode["source"]?.asText().orEmpty()
        val provider = findProvider(source) ?: return null
        val id = "vj-${UUID.randomUUID()}"
        val job = verifierScope.launch {
            try {
                provider.extractorVerifierJob(extractorData)
            } catch (_: NotImplementedError) {
                // Providers that do not override extractorVerifierJob throw NotImplementedError;
                // official GeneratorPlayer.loadExtractorJob runs inside ioSafe and ignores it.
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Throwable) {
                SidecarLog.warn(
                    "${provider.name}: extractorVerifierJob failed: ${failure.javaClass.simpleName}: ${failure.message}",
                )
            } finally {
                verifierJobs.remove(id)
            }
        }
        verifierJobs[id] = VerifierEntry(id, provider.name, job)
        SidecarLog.debug { "started verifier job $id for provider=${provider.name}" }
        return StartedVerifierJob(id)
    }

    /** Cancels a running verifier job; idempotent. */
    fun cancelVerifierJob(id: String) {
        val entry = verifierJobs.remove(id) ?: return
        entry.job.cancel()
        SidecarLog.debug { "cancelled verifier job $id for provider=${entry.providerName}" }
    }

    /** Closes every interceptor, body, and verifier job belonging to the unloaded providers. */
    fun cleanupForProviders(providerNames: Set<String>) {
        if (providerNames.isEmpty()) return
        for (session in interceptors.values) {
            if (session.providerName in providerNames) closeVideoInterceptor(session.id)
        }
        for (entry in verifierJobs.values) {
            if (entry.providerName in providerNames) cancelVerifierJob(entry.id)
        }
    }

    /** Closes idle bodies and interceptors that have not been touched within their idle limits. */
    fun sweepIdle() {
        val now = clock()
        for (body in bodies.values) {
            if (now - body.lastUsedMs > idleBodyMs) closeBody(body.id)
        }
        for (session in interceptors.values) {
            if (now - session.lastUsedMs > idleInterceptorMs) closeVideoInterceptor(session.id)
        }
    }

    internal fun activeInterceptors(): Int = interceptors.size
    internal fun activeBodies(): Int = bodies.size
    internal fun activeVerifierJobs(): Int = verifierJobs.size

    private fun closeOpenBodyLocked(openBody: OpenBody) {
        if (openBody.closed) return
        openBody.closed = true
        bodies.remove(openBody.id, openBody)
        runCatching { openBody.response.close() }
    }
}

internal fun rebuildExtractorLink(node: JsonNode): ExtractorLink = runBlocking {
    val source = node["source"]?.asText().orEmpty()
    val name = node["name"]?.asText().orEmpty()
    val url = node["url"]?.asText() ?: error("link is missing url")
    val referer = node["referer"]?.asText().orEmpty()
    val quality = node["quality"]?.asInt() ?: 0
    val extractorData = node["extractorData"]?.takeUnless { it.isNull }?.asText()
    val linkType = parseExtractorLinkType(node["type"]?.asText())
    val headers = parseHeadersMap(node["headers"])
    val audioTracks = parseAudioTracks(node["audioTracks"])
    val kid = node["kid"]?.takeUnless { it.isNull }?.asText()
    val key = node["key"]?.takeUnless { it.isNull }?.asText()
    if (kid != null || key != null) {
        newDrmExtractorLink(source, name, url, linkType, CLEARKEY_JAVA_UUID) {
            this.referer = referer
            this.quality = quality
            this.headers = headers
            this.extractorData = extractorData
            this.kid = kid
            this.key = key
            this.audioTracks = audioTracks
        }
    } else {
        newExtractorLink(source, name, url, linkType) {
            this.referer = referer
            this.quality = quality
            this.headers = headers
            this.extractorData = extractorData
            this.audioTracks = audioTracks
        }
    }
}

private fun parseExtractorLinkType(raw: String?): ExtractorLinkType =
    ExtractorLinkType.entries.firstOrNull { it.name.equals(raw, ignoreCase = true) }
        ?: ExtractorLinkType.VIDEO

private fun parseHeadersMap(node: JsonNode?): Map<String, String> {
    if (node == null || !node.isObject) return emptyMap()
    val out = LinkedHashMap<String, String>()
    val fields = node.fields()
    while (fields.hasNext()) {
        val (k, v) = fields.next()
        if (!v.isNull) out[k] = v.asText()
    }
    return out
}

private suspend fun parseAudioTracks(node: JsonNode?) =
    if (node == null || !node.isArray) {
        emptyList()
    } else {
        node.mapNotNull { item ->
            val trackUrl = item["url"]?.takeUnless { it.isNull }?.asText() ?: return@mapNotNull null
            val trackHeaders = parseHeadersMap(item["headers"])
            newAudioFile(trackUrl) {
                if (trackHeaders.isNotEmpty()) headers = trackHeaders
            }
        }
    }

internal fun parseHeaderPairs(node: JsonNode?): List<Pair<String, String>> {
    if (node == null) return emptyList()
    if (node.isArray) {
        return node.mapNotNull { entry ->
            when {
                entry.isArray && entry.size() >= 2 -> entry[0].asText() to entry[1].asText()
                entry.isObject -> {
                    val name = entry["name"]?.asText() ?: return@mapNotNull null
                    val value = entry["value"]?.asText().orEmpty()
                    name to value
                }
                else -> null
            }
        }
    }
    if (node.isObject) {
        val out = mutableListOf<Pair<String, String>>()
        val fields = node.fields()
        while (fields.hasNext()) {
            val (k, v) = fields.next()
            if (!v.isNull) out.add(k to v.asText())
        }
        return out
    }
    return emptyList()
}
