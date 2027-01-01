package sidecar.settingsui

import org.jetbrains.skiko.OS
import org.jetbrains.skiko.hostId
import org.jetbrains.skiko.hostOs
import sidecar.SidecarLog
import java.io.IOException
import java.io.InputStream
import java.nio.file.Files
import java.nio.file.Path
import java.util.UUID

/**
 * Unpacks the native part of Skiko, which draws the plugins' windows, before Skiko looks for it.
 *
 * Skiko can unpack itself, but does so with `File.createTempFile`, and that asks Windows about the
 * drive the folder is on. A plugin's process may not: its sandbox sees only its own folders, so no
 * plugin window could ever open there.
 *
 * Not needed in a packed sidecar: the build puts these files into the program's own folder, and
 * `java.options` names it (`LibraryPacker`).
 */
internal object DrawingLibrary {
    private const val DATA_PATH = "skiko.data.path"
    private const val LIBRARY_PATH = "skiko.library.path"

    private val prepared by lazy {
        val folder = System.getProperty(DATA_PATH)
        if (hostOs == OS.Windows && folder != null && System.getProperty(LIBRARY_PATH) == null) {
            val library = "skiko-$hostId.dll"
            val unpacked = unpack(Path.of(folder), library, listOf(library, "icudtl.dat"), ::packed)
            System.setProperty(LIBRARY_PATH, unpacked.toString())
        }
    }

    /** Call before the first use of Skia. Where Skiko can help itself this does nothing. */
    fun prepare() = prepared

    private fun packed(name: String): InputStream =
        OS::class.java.getResourceAsStream("/$name") ?: throw IOException("$name is not packed with the runtime")

    /**
     * Puts [files] into a folder named after the exact build of [library] and returns that folder.
     * Every plugin's process may do this at the same time: a file appears whole or not at all.
     */
    fun unpack(root: Path, library: String, files: List<String>, packed: (String) -> InputStream): Path {
        val build = packed("$library.sha256").use { it.readBytes().decodeToString() }.trim().take(64)
        require(build.isNotEmpty() && build.all(Char::isLetterOrDigit)) { "the build of $library is not known" }
        val folder = Files.createDirectories(root.resolve(build))
        files.filterNot { Files.exists(folder.resolve(it)) }.forEach { name -> put(folder, name, packed) }
        return folder
    }

    private fun put(folder: Path, name: String, packed: (String) -> InputStream) {
        val part = folder.resolve("$name.${UUID.randomUUID()}.part")
        try {
            packed(name).use { Files.copy(it, part) }
            // In one folder this is a rename, so the file appears whole. Never ATOMIC_MOVE, which replaces: Windows
            // lets nobody near a file while that happens, and another process may be loading it by now.
            Files.move(part, folder.resolve(name))
            SidecarLog.info("unpacked $name")
        } catch (failed: IOException) {
            // Another process was faster: its file is the same, and it stays.
            if (!Files.exists(folder.resolve(name))) throw failed
        } finally {
            Files.deleteIfExists(part)
        }
    }
}
