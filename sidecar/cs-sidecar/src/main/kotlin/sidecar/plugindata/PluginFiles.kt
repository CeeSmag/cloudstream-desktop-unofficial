package sidecar.plugindata

import sidecar.SidecarLog
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.nio.file.DirectoryNotEmptyException
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.nio.file.Path
import java.nio.file.StandardOpenOption.CREATE
import java.nio.file.StandardOpenOption.TRUNCATE_EXISTING
import java.nio.file.StandardOpenOption.WRITE
import java.nio.file.attribute.BasicFileAttributes

/** A piece of one of a plugin's files; [path] is `<place>/<path below it>` with `/` on every system. */
internal data class FilePart(val path: String, val offset: Long, val base64: String, val last: Boolean)

/** One of a plugin's files that goes along when the plugin changes sides. */
internal data class StoredFile(val path: String, val file: Path)

/**
 * The folders in a data folder that belong to one plugin: what it stored itself, and what its settings
 * screen did. Links are neither followed nor taken along: what they lead to is not the plugin's.
 */
internal class PluginFiles(private val root: File, plugin: PluginNames) {
    private val places: Map<String, Path> = mapOf(
        "own" to "Extensions/" + plugin.internal.replace(Regex("[^a-zA-Z0-9._-]"), "_"),
        "screen" to "plugin_ui_" + plugin.internal,
    ).filterValues { folder -> folder.split('/').all(::isPlainName) }
        .mapValues { (_, folder) -> root.toPath().resolve(folder) }

    /** What goes along, in a fixed order: neither caches, which are made again, nor code. */
    fun stored(): List<StoredFile> {
        val found = mutableListOf<StoredFile>()
        var bytes = 0L
        for ((place, folder) in places) {
            if (!isReally(folder)) continue
            walk(folder, place) { path, file, size ->
                val why = when {
                    !path.split('/').all(::isPlainName) -> "its name cannot be used everywhere"
                    looksLikeCode(file) -> "it is code"
                    found.size >= MAX_FILES || bytes + size > MAX_BYTES -> "there is too much"
                    else -> null
                }
                if (why == null) {
                    bytes += size
                    found += StoredFile(path, file)
                } else {
                    SidecarLog.warn("a file of a plugin stays where it is: $why (${file.fileName})")
                }
            }
        }
        return found.sortedBy { it.path }
    }

    fun write(part: FilePart, bytes: ByteArray) {
        val names = part.path.split('/')
        val place = requireNotNull(places[names.first()]) { "no such place: ${names.first()}" }
        require(names.size in 2..MAX_DEPTH && names.all(::isPlainName)) { "not a file of a plugin: ${part.path}" }
        require(!isCodeName(names.last()) && (part.offset > 0 || !startsLikeCode(bytes))) { "code is not taken over: ${part.path}" }
        val target = names.drop(1).fold(place, Path::resolve)
        Files.createDirectories(target.parent)
        val how = if (part.offset == 0L) setOf(CREATE, WRITE, TRUNCATE_EXISTING, NOFOLLOW_LINKS) else setOf(WRITE, NOFOLLOW_LINKS)
        FileChannel.open(target, how).use { out ->
            require(out.size() == part.offset) { "a piece of ${part.path} is missing" }
            out.position(part.offset)
            val left = ByteBuffer.wrap(bytes)
            while (left.hasRemaining()) out.write(left)
            if (part.last) out.force(true)
        }
    }

    /** Deletes what [stored] lists and the caches; what stayed behind when the plugin left is kept. */
    fun delete() {
        stored().forEach { Files.deleteIfExists(it.file) }
        places.values.filter(::isReally).forEach { folder ->
            CACHES.forEach { deleteTree(it.split('/').fold(folder, Path::resolve)) }
            deleteEmptyFolders(folder)
        }
    }

    /**
     * Whether [folder] is there and neither a link nor below one, which could lead out of the data folder.
     * Looked at step by step: `toRealPath` lists every folder from the drive on, which the sandbox refuses.
     */
    private fun isReally(folder: Path): Boolean {
        val steps = root.toPath().relativize(folder).runningFold(root.toPath(), Path::resolve).drop(1)
        return steps.all { step ->
            Files.isDirectory(step, NOFOLLOW_LINKS) &&
                !Files.readAttributes(step, BasicFileAttributes::class.java, NOFOLLOW_LINKS).isLink()
        }
    }

    private fun walk(folder: Path, path: String, depth: Int = 1, found: (String, Path, Long) -> Unit) {
        if (depth > MAX_DEPTH || path.substringAfter('/', "") in CACHES) return
        for (entry in entriesOf(folder)) {
            val attributes = Files.readAttributes(entry, BasicFileAttributes::class.java, NOFOLLOW_LINKS)
            val name = "$path/${entry.fileName}"
            when {
                attributes.isLink() -> Unit
                attributes.isDirectory -> walk(entry, name, depth + 1, found)
                attributes.isRegularFile -> found(name, entry, attributes.size())
            }
        }
    }

    private fun deleteTree(folder: Path) {
        if (!Files.exists(folder, NOFOLLOW_LINKS)) return
        val attributes = Files.readAttributes(folder, BasicFileAttributes::class.java, NOFOLLOW_LINKS)
        if (attributes.isDirectory && !attributes.isLink()) entriesOf(folder).forEach(::deleteTree)
        Files.delete(folder)
    }

    private fun deleteEmptyFolders(folder: Path) {
        for (entry in entriesOf(folder)) {
            val attributes = Files.readAttributes(entry, BasicFileAttributes::class.java, NOFOLLOW_LINKS)
            if (attributes.isDirectory && !attributes.isLink()) deleteEmptyFolders(entry)
        }
        try {
            Files.delete(folder)
        } catch (_: DirectoryNotEmptyException) {
            // Something stayed behind in it.
        }
    }

    private fun entriesOf(folder: Path): List<Path> =
        Files.newDirectoryStream(folder).use { it.toList() }.sortedBy { it.fileName.toString() }

    /** Windows' junctions count as folders for Java, and as something "other" as well. */
    private fun BasicFileAttributes.isLink() = isSymbolicLink || isOther

    private fun looksLikeCode(file: Path): Boolean {
        if (isCodeName(file.fileName.toString())) return true
        return startsLikeCode(Files.newInputStream(file).use { it.readNBytes(CODE_STARTS.maxOf(ByteArray::size)) })
    }

    private fun isCodeName(name: String) = name.substringAfterLast('.', "").lowercase() in CODE_NAMES

    private fun startsLikeCode(start: ByteArray) =
        CODE_STARTS.any { start.size >= it.size && start.copyOf(it.size).contentEquals(it) }

    companion object {
        const val MAX_FILES = 20_000
        const val MAX_BYTES = 256L * 1024 * 1024
        private const val MAX_DEPTH = 32
        private const val MAX_NAME = 200

        /** The cache folders of an Android context, below the place of the plugin's files. */
        private val CACHES = listOf("storage/cache", "storage/code_cache", "storage/external/cache", "cache", "code_cache", "external/cache")

        private val CODE_NAMES = setOf(
            "jar", "class", "dex", "odex", "apk", "cs3", "dll", "so", "dylib", "exe", "com", "scr", "msi",
            "bat", "cmd", "ps1", "vbs", "lnk", "sh",
        )

        /** Windows, Linux and macOS programs and libraries, Java classes, Android's DEX. */
        private val CODE_STARTS = listOf(
            byteArrayOf('M'.code.toByte(), 'Z'.code.toByte()),
            byteArrayOf(0x7f, 'E'.code.toByte(), 'L'.code.toByte(), 'F'.code.toByte()),
            byteArrayOf(0xCF.toByte(), 0xFA.toByte(), 0xED.toByte(), 0xFE.toByte()),
            byteArrayOf(0xCA.toByte(), 0xFE.toByte(), 0xBA.toByte(), 0xBE.toByte()),
            byteArrayOf('d'.code.toByte(), 'e'.code.toByte(), 'x'.code.toByte(), '\n'.code.toByte()),
        )

        private val DEVICE_NAMES = Regex("(?i)(con|prn|aux|nul|com[0-9]|lpt[0-9])(\\..*)?")

        /** A name that means the same single file or folder on every system. */
        fun isPlainName(name: String): Boolean =
            name.isNotBlank() && name.length <= MAX_NAME && !name.endsWith('.') && !name.endsWith(' ') &&
                name.none { it.isISOControl() || it in "\\/:*?\"<>|" } && !DEVICE_NAMES.matches(name)
    }
}

/** Reads up to [size] bytes of this file from [offset] on; fewer only at its end. */
internal fun Path.readPiece(offset: Long, size: Int): ByteArray {
    try {
        return Files.newInputStream(this).use { input: InputStream ->
            input.skipNBytes(offset)
            input.readNBytes(size)
        }
    } catch (failure: IOException) {
        throw IOException("$fileName could not be read: ${failure.message}", failure)
    }
}
