/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/subtitles/AbstractSubProvider.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Replaced Android androidx.core.net.toUri with java.io.File.toURI().toString().
 * - Confined temp files to CloudStreamApp cacheDir (subtitles_tmp) with deleteOnExit cleanup.
 * - Enforced a 32 MiB cap on downloads and extracted zip bytes, a 64-entry zip cap, and
 *   zip-slip path rejection so malicious archives cannot exhaust disk or escape temp storage.
 */
package com.lagradost.cloudstream3.subtitles

import com.lagradost.cloudstream3.CloudStreamApp
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.ui.player.SubtitleOrigin
import okio.Buffer
import okio.BufferedSource
import okio.buffer
import okio.sink
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.util.zip.ZipInputStream

/**
 * A builder for subtitle files.
 * @see addUrl
 * @see addFile
 */
class SubtitleResource {
    private fun tempRoot(): File {
        val base = runCatching { CloudStreamApp.context?.cacheDir }.getOrNull()
            ?: File(System.getProperty("java.io.tmpdir"))
        return File(base, "subtitles_tmp").apply { mkdirs() }
    }

    // Files.createTempFile: File.createTempFile fails with "Access is denied" inside the Windows
    // plugin sandbox (AppContainer), even in a folder the sandbox may write.
    private fun createTempSubtitleFile(prefix: String): File =
        Files.createTempFile(tempRoot().toPath(), prefix, ".tmp").toFile().apply { deleteOnExit() }

    fun downloadFile(source: BufferedSource): File {
        val file = createTempSubtitleFile("temp-subtitle")
        try {
            source.use { input ->
                file.sink().buffer().use { out ->
                    val buffer = Buffer()
                    var total = 0L
                    while (true) {
                        val read = input.read(buffer, COPY_CHUNK_BYTES)
                        if (read == -1L) break
                        total += read
                        if (total > MAX_SUBTITLE_BYTES) {
                            throw IOException("Subtitle download exceeded $MAX_SUBTITLE_BYTES byte limit")
                        }
                        out.write(buffer, read)
                    }
                }
            }
            return file
        } catch (t: Throwable) {
            file.delete()
            throw t
        }
    }

    private fun validateZipEntryName(entryName: String) {
        if (entryName.isBlank()) throw SecurityException("Empty zip entry name")
        val normalized = entryName.replace('\\', '/')
        if (normalized.startsWith("/") || normalized.contains(":")) {
            throw SecurityException("Disallowed absolute zip entry path: $entryName")
        }
        if (normalized.split('/').any { it == ".." }) {
            throw SecurityException("Zip-slip path traversal rejected: $entryName")
        }
    }

    internal fun unzip(file: File): List<Pair<String, File>> {
        val entries = mutableListOf<Pair<String, File>>()
        var totalExtracted = 0L
        var entryCount = 0

        try {
            ZipInputStream(file.inputStream()).use { zipInputStream ->
                var zipEntry = zipInputStream.nextEntry
                val chunk = ByteArray(COPY_CHUNK_BYTES.toInt())

                while (zipEntry != null) {
                    if (!zipEntry.isDirectory) {
                        validateZipEntryName(zipEntry.name)
                        entryCount++
                        if (entryCount > MAX_ZIP_ENTRIES) {
                            throw IOException("Subtitle archive exceeded $MAX_ZIP_ENTRIES entry limit")
                        }

                        val tempFile = createTempSubtitleFile("unzipped-subtitle")
                        entries.add(zipEntry.name to tempFile)

                        tempFile.outputStream().use { out ->
                            while (true) {
                                val read = zipInputStream.read(chunk)
                                if (read == -1) break
                                totalExtracted += read
                                if (totalExtracted > MAX_SUBTITLE_BYTES) {
                                    throw IOException("Subtitle archive extraction exceeded $MAX_SUBTITLE_BYTES byte limit")
                                }
                                out.write(chunk, 0, read)
                            }
                        }
                    }
                    zipEntry = zipInputStream.nextEntry
                }
            }
            return entries
        } catch (t: Throwable) {
            entries.forEach { (_, extracted) -> extracted.delete() }
            throw t
        }
    }

    data class SingleSubtitleResource(
        val name: String?,
        val url: String,
        val origin: SubtitleOrigin,
    ) {
        companion object {
        }
    }

    private val resources: MutableList<SingleSubtitleResource> = mutableListOf()

    fun getSubtitles(): List<SingleSubtitleResource> {
        return resources.toList()
    }

    fun addUrl(url: String?, name: String? = null) {
        if (url == null) return
        this.resources.add(
            SingleSubtitleResource(name, url, SubtitleOrigin.URL),
        )
    }

    fun addFile(file: File, name: String? = null) {
        this.resources.add(
            SingleSubtitleResource(name, file.toURI().toString(), SubtitleOrigin.DOWNLOADED_FILE),
        )
        file.deleteOnExit()
    }

    suspend fun addZipUrl(
        url: String,
        nameGenerator: (String, File) -> String? = { _, _ -> null },
    ) {
        val source = app.get(url).okhttpResponse.body.source()
        val zip = downloadFile(source)
        val realFiles = try {
            unzip(zip)
        } finally {
            zip.delete()
        }
        realFiles.forEach { (name, subtitleFile) ->
            addFile(subtitleFile, nameGenerator(name, subtitleFile))
        }
    }

    companion object {
        const val MAX_SUBTITLE_BYTES = 32L * 1024L * 1024L
        const val MAX_ZIP_ENTRIES = 64
        private const val COPY_CHUNK_BYTES = 8192L

    }
}
