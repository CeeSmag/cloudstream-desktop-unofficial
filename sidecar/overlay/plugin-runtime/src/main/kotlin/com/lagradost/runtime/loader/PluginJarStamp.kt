package com.lagradost.runtime.loader

import com.lagradost.common.logging.AppLogger
import java.io.File
import java.io.IOException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest

/**
 * Ties a converted (or secured) plugin jar, and a failed-conversion marker, to the exact plugin
 * bytes it came from.
 *
 * Upstream reused a converted jar when it was newer on disk than the plugin. A refused update
 * puts the previous plugin back with its old modification time, so the refused version's jar was
 * loaded in its place, at once and on every later launch; a manual revert ran the newer version
 * the same way. Now a jar is reused only when its stamp, `<jar>.sha256`, holds the SHA-256 of the
 * plugin file being loaded.
 *
 * Crash safety: the stamp is removed before a jar is rewritten and written (temporary file, then
 * atomic rename) only after the new jar is complete, so an interrupted conversion leaves no stamp
 * and the next load converts again. A jar without a stamp (made before this change) is rebuilt.
 *
 * The temporary file comes from `Files.createTempFile`, never `File.createTempFile`: inside the
 * Windows plugin sandbox (AppContainer) the latter fails with "Access is denied" in a folder the
 * sandbox may write, so no stamp was ever written and every load converted the plugin again
 * (proved by `extension_runtime`'s live test `a_sandboxed_plugin_loader_can_stamp_its_converted_jar`).
 */
object PluginJarStamp {
    /** Suffix of the stamp file written next to a converted jar. */
    const val STAMP_SUFFIX: String = ".sha256"

    private const val DIGEST_ALGORITHM = "SHA-256"
    private const val READ_BUFFER_BYTES = 64 * 1024

    /** Between a plugin's name and a digest in [failureKey]; never part of a file name. */
    private const val FAILURE_KEY_SEPARATOR = "#"

    /** Hex digits in a SHA-256 written as hex. */
    private const val DIGEST_HEX_CHARS = 64

    /** Lowercase hex SHA-256 of [source], read in chunks. */
    fun digestOf(source: File): String {
        val digest = MessageDigest.getInstance(DIGEST_ALGORITHM)
        source.inputStream().use { input ->
            val buffer = ByteArray(READ_BUFFER_BYTES)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().joinToString("") { byte -> "%02x".format(byte) }
    }

    /** The stamp file of [jar]. */
    fun stampFileOf(jar: File): File = File(jar.parentFile, jar.name + STAMP_SUFFIX)

    /** True when [jar] exists and its stamp names [sourceDigest]. */
    fun matches(jar: File, sourceDigest: String): Boolean =
        jar.isFile && readDigest(stampFileOf(jar)) == sourceDigest

    /**
     * Removes the stamp of [jar] before the jar is rewritten.
     *
     * @throws IOException when a stamp exists and cannot be removed: rewriting the jar under a stamp
     *   that names other bytes would bring the stale reuse back, so the load fails instead.
     */
    fun forget(jar: File) {
        val stamp = stampFileOf(jar)
        if (!Files.deleteIfExists(stamp.toPath()) && stamp.exists()) {
            throw IOException("could not remove ${stamp.name}; refusing to rewrite ${jar.name} under it")
        }
    }

    /**
     * Records that [jar] was made from the plugin whose digest is [sourceDigest]. A failure is
     * logged and the jar stays unstamped, which only costs a conversion on the next load.
     */
    fun record(jar: File, sourceDigest: String) {
        writeDigest(stampFileOf(jar), sourceDigest)
    }

    /**
     * True when the failed-conversion [marker] applies to the plugin whose digest is [sourceDigest].
     * A marker this loader wrote names the digest that failed; an empty marker (upstream's, or one
     * written by hand) still applies to any version, as upstream intends.
     */
    fun failureApplies(marker: File, sourceDigest: String): Boolean {
        if (!marker.isFile) return false
        val recorded = readText(marker) ?: return true
        return recorded.isEmpty() || recorded == sourceDigest
    }

    /** Writes a failed-conversion [marker] that applies only to [sourceDigest]. */
    fun recordFailure(marker: File, sourceDigest: String) {
        writeDigest(marker, sourceDigest)
    }

    /**
     * Key of a failed conversion in the loader's in-process failure set: the plugin's name and the
     * digest that failed, so a refused version does not block the version put back after it.
     */
    fun failureKey(baseName: String, sourceDigest: String): String = "$baseName$FAILURE_KEY_SEPARATOR$sourceDigest"

    /** Removes every recorded failure of [baseName] (any version, and upstream's name-only key). */
    fun forgetFailures(failures: MutableSet<String>, baseName: String) {
        val versionPrefix = "$baseName$FAILURE_KEY_SEPARATOR"
        failures.removeIf { key -> key == baseName || key.startsWith(versionPrefix) }
    }

    private fun readDigest(file: File): String? =
        readText(file)?.takeIf { text -> text.length == DIGEST_HEX_CHARS }

    private fun readText(file: File): String? =
        try {
            if (file.isFile) file.readText(Charsets.US_ASCII).trim() else null
        } catch (error: IOException) {
            AppLogger.w("[PluginLoader] Could not read ${file.name} (${error.message}); treating it as missing.")
            null
        }

    private fun writeDigest(target: File, sourceDigest: String) {
        val folder = target.absoluteFile.parentFile ?: return
        var temporary: File? = null
        try {
            folder.mkdirs()
            val written = Files.createTempFile(folder.toPath(), target.name, ".tmp").toFile()
            temporary = written
            written.writeText(sourceDigest, Charsets.US_ASCII)
            moveIntoPlace(written, target)
            temporary = null
        } catch (error: IOException) {
            AppLogger.w("[PluginLoader] Could not write ${target.name} (${error.message}); the next load converts again.")
        } finally {
            temporary?.delete()
        }
    }

    private fun moveIntoPlace(written: File, target: File) {
        try {
            Files.move(
                written.toPath(),
                target.toPath(),
                StandardCopyOption.REPLACE_EXISTING,
                StandardCopyOption.ATOMIC_MOVE,
            )
        } catch (_: AtomicMoveNotSupportedException) {
            Files.move(written.toPath(), target.toPath(), StandardCopyOption.REPLACE_EXISTING)
        }
    }
}
