/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/DownloaderTestImpl.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - The client is always built by URLStub.buildSafeOkHttpClient(...): the SSRF guard, GuardedResolver
 *   DNS, the Cloudflare interceptors and fastFallback(false) apply to every NewPipe request, as they
 *   do to every plugin client.
 * - An answer is read up to MAX_RESPONSE_BYTES, never more (RULES: bounded HTTP body reads).
 * - The single instance is created under a lock: the sidecar runs many calls at once.
 */
package com.lagradost.cloudstream3

import com.lagradost.runtime.loader.stubs.URLStub
import okhttp3.OkHttpClient
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import org.schabi.newpipe.extractor.downloader.Downloader
import org.schabi.newpipe.extractor.downloader.Request
import org.schabi.newpipe.extractor.downloader.Response
import org.schabi.newpipe.extractor.exceptions.ReCaptchaException
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.TimeUnit

/** How long NewPipe waits for an answer to go on arriving (the official value). */
private const val READ_TIMEOUT_SECONDS = 30L

/**
 * The largest answer read. A YouTube watch page or player script is a few MB; anything far bigger
 * is not one of them.
 */
private const val MAX_RESPONSE_BYTES = 16 * 1024 * 1024

/** HTTP 429: YouTube asks for a reCaptcha, which NewPipe reports as [ReCaptchaException]. */
private const val TOO_MANY_REQUESTS = 429

/** Bytes read from an answer at a time. */
private const val READ_CHUNK_BYTES = 8 * 1024

/** NewPipe's downloader: the HTTP client the library's YouTube extractor reads through. */
class DownloaderTestImpl private constructor(
    internal val client: OkHttpClient,
    private val maxResponseBytes: Int,
) : Downloader() {

    override fun execute(request: Request): Response {
        val response = client.newCall(okHttpRequest(request)).execute()
        response.use {
            if (it.code == TOO_MANY_REQUESTS) {
                throw ReCaptchaException("reCaptcha Challenge requested", request.url())
            }
            val charset = it.body.contentType()?.charset() ?: Charsets.UTF_8
            val body = readAtMost(it.body.byteStream(), maxResponseBytes).toString(charset)
            return Response(it.code, it.message, it.headers.toMultimap(), body, it.request.url.toString())
        }
    }

    private fun okHttpRequest(request: Request): okhttp3.Request {
        val dataToSend: ByteArray? = request.dataToSend()
        val requestBody: RequestBody? = dataToSend?.toRequestBody(null, 0, dataToSend.size)
        val builder = okhttp3.Request.Builder()
            .method(request.httpMethod(), requestBody)
            .url(request.url())
            .addHeader("User-Agent", USER_AGENT)
        for ((name, values) in request.headers()) {
            if (values.size > 1) {
                builder.removeHeader(name)
                values.forEach { value -> builder.addHeader(name, value) }
            } else if (values.size == 1) {
                builder.header(name, values.first())
            }
        }
        return builder.build()
    }

    companion object {
        private const val USER_AGENT =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/116.0.0.0 Safari/537.36"

        @Volatile
        private var instance: DownloaderTestImpl? = null

        /**
         * Creates the downloader over [builder] (a plain one when `null`), always through the
         * plugin network guard. Like upstream, meant to be called once.
         */
        @JvmStatic
        fun init(builder: OkHttpClient.Builder?): DownloaderTestImpl? = synchronized(this) {
            val created = guarded(builder ?: OkHttpClient.Builder())
            instance = created
            created
        }

        /** The downloader, created on first use. */
        @JvmStatic
        fun getInstance(): DownloaderTestImpl =
            instance ?: synchronized(this) { instance ?: guarded(OkHttpClient.Builder()).also { instance = it } }

        private fun guarded(builder: OkHttpClient.Builder): DownloaderTestImpl {
            builder.readTimeout(READ_TIMEOUT_SECONDS, TimeUnit.SECONDS)
            return DownloaderTestImpl(URLStub.buildSafeOkHttpClient(builder), MAX_RESPONSE_BYTES)
        }

        /** Tests: a downloader over [client] as it is, to talk to a local test server. */
        internal fun forClient(client: OkHttpClient, maxResponseBytes: Int = MAX_RESPONSE_BYTES) =
            DownloaderTestImpl(client, maxResponseBytes)

        /** Tests: forget the instance, so the race of its first creation can be run again. */
        internal fun forgetInstanceForTests() = synchronized(this) { instance = null }
    }
}

/** Reads [stream] whole, refusing it once it passes [limit] bytes. */
private fun readAtMost(stream: InputStream, limit: Int): ByteArray {
    val out = ByteArrayOutputStream()
    val chunk = ByteArray(READ_CHUNK_BYTES)
    while (true) {
        val read = stream.read(chunk)
        if (read < 0) return out.toByteArray()
        if (out.size() + read > limit) throw IOException("answer is over $limit bytes")
        out.write(chunk, 0, read)
    }
}
