package com.lagradost.runtime.loader.stubs

import android.content.Context
import com.lagradost.common.platform.PlatformPaths
import com.lagradost.runtime.loader.ExtensionLoader
import com.lagradost.runtime.loader.PluginTrust
import java.io.File
import java.io.FileFilter
import java.io.FilenameFilter
import java.io.IOException
import java.net.URI
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.ConcurrentHashMap

/**
 * Stands in for what a plugin does with files: everything happens in its own folder, as
 * [PluginFileSecurityStub] decides, or not at all. Which calls come here is in `FileRules`.
 *
 * A question about a place outside is answered as if nothing were there, and a change does nothing
 * (that is how `java.io.File` reports failure too); opening or handing on such a file is refused.
 * Trusted plugins are left alone, except for the `check…` functions, which always held for them.
 */
@Suppress("TooManyFunctions")
object FileAccessStub {

    private const val CACHE = "cache"
    private const val DEFAULT_PREFIX = 1
    private const val DEFAULT_SUFFIX = 2
    private const val DEFAULT_FOLDER = 4

    /** Of a temporary file's name: the least the JDK takes, the most Windows and Linux take, and the most the random part needs. */
    private const val MIN_PREFIX = 3
    private const val MAX_NAME = 255
    private const val RANDOM_DIGITS = 20

    /** Where a context keeps files that was made without a plugin's folder. */
    private val folderOfNobody: File by lazy { Context.getDefaultBaseDir().normalize() }

    /** Each plugin's folder as the system spells it: to ask for that again is most of what a check costs. */
    private val ownFolders = ConcurrentHashMap<String, File>()

    // Checks of paths on their way out; the result is what the call gets instead.

    @JvmStatic
    fun checkPath(path: String): String {
        val name = nameInFolderOfNobody(path) ?: return pathInOwnFolder(path) ?: PluginFileSecurityStub.checkPath(path)
        val own = File(PluginFileSecurityStub.checkPath(name))
        // The context made its folder when it was asked for it; here that is this plugin's own.
        (if (File(name).parent == null) own else own.parentFile).mkdirs()
        return own.path
    }

    @JvmStatic
    fun checkChild(parent: String?, child: String): String = checkPath(File(parent, child).path)

    @JvmStatic
    fun checkChild(parent: File?, child: String): String = checkPath(File(parent, child).path)

    @JvmStatic
    fun checkUri(address: URI): String = checkPath(File(address).path)

    /** The file as a plain `File`: a subclass of the plugin could tell another path later. */
    @JvmStatic
    fun checkFile(file: File): File {
        val path = checkPath(file.path)
        return if (file.javaClass == File::class.java && file.path == path) file else File(path)
    }

    @JvmStatic
    fun guardPath(path: String?): String? = if (path == null || PluginTrust.callerIsTrusted()) path else checkPath(path)

    @JvmStatic
    fun guardFile(file: File?): File? = if (file == null || PluginTrust.callerIsTrusted()) file else checkFile(file)

    @JvmStatic
    fun guardFiles(files: Array<File?>?): Array<File?>? =
        if (files == null || PluginTrust.callerIsTrusted()) files else Array(files.size) { at -> files[at]?.let(::checkFile) }

    @JvmStatic
    fun guardNioPath(path: Path?): Path? = if (path == null || PluginTrust.callerIsTrusted()) path else checkFile(path.toFile()).toPath()

    @JvmStatic
    fun getPath(first: String, vararg more: String): Path = File(checkPath(more.fold(File(first), ::File).path)).toPath()

    @JvmStatic
    fun getPath(address: URI): Path = File(checkUri(address)).toPath()

    // Stand-ins for the methods of `java.io.File`.

    @JvmStatic
    fun exists(file: File): Boolean = asked(file, false) { it.exists() }

    @JvmStatic
    fun isFile(file: File): Boolean = asked(file, false) { it.isFile }

    @JvmStatic
    fun isDirectory(file: File): Boolean = asked(file, false) { it.isDirectory }

    @JvmStatic
    fun isHidden(file: File): Boolean = asked(file, false) { it.isHidden }

    @JvmStatic
    fun canRead(file: File): Boolean = asked(file, false) { it.canRead() }

    @JvmStatic
    fun canWrite(file: File): Boolean = asked(file, false) { it.canWrite() }

    @JvmStatic
    fun canExecute(file: File): Boolean = asked(file, false) { it.canExecute() }

    @JvmStatic
    fun length(file: File): Long = asked(file, 0) { it.length() }

    @JvmStatic
    fun lastModified(file: File): Long = asked(file, 0) { it.lastModified() }

    @JvmStatic
    fun getTotalSpace(file: File): Long = asked(file, 0) { it.totalSpace }

    @JvmStatic
    fun getFreeSpace(file: File): Long = asked(file, 0) { it.freeSpace }

    @JvmStatic
    fun getUsableSpace(file: File): Long = asked(file, 0) { it.usableSpace }

    @JvmStatic
    fun delete(file: File): Boolean = inside(file, false) { it.delete() }

    @JvmStatic
    fun deleteOnExit(file: File) = inside(file, Unit) { it.deleteOnExit() }

    @JvmStatic
    fun mkdir(file: File): Boolean = inside(file, false) { it.mkdir() }

    @JvmStatic
    fun mkdirs(file: File): Boolean = inside(file, false) { it.mkdirs() }

    @JvmStatic
    fun setLastModified(file: File, time: Long): Boolean = inside(file, false) { it.setLastModified(time) }

    @JvmStatic
    fun setReadOnly(file: File): Boolean = inside(file, false) { it.setReadOnly() }

    @JvmStatic
    fun setReadable(file: File, isReadable: Boolean): Boolean = setReadable(file, isReadable, true)

    @JvmStatic
    fun setReadable(file: File, isReadable: Boolean, ownerOnly: Boolean): Boolean = inside(file, false) { it.setReadable(isReadable, ownerOnly) }

    @JvmStatic
    fun setWritable(file: File, isWritable: Boolean): Boolean = setWritable(file, isWritable, true)

    @JvmStatic
    fun setWritable(file: File, isWritable: Boolean, ownerOnly: Boolean): Boolean = inside(file, false) { it.setWritable(isWritable, ownerOnly) }

    @JvmStatic
    fun setExecutable(file: File, isExecutable: Boolean): Boolean = setExecutable(file, isExecutable, true)

    @JvmStatic
    fun setExecutable(file: File, isExecutable: Boolean, ownerOnly: Boolean): Boolean =
        inside(file, false) { it.setExecutable(isExecutable, ownerOnly) }

    @JvmStatic
    fun list(file: File): Array<String>? = asked(file, null) { it.list() }

    @JvmStatic
    fun list(file: File, filter: FilenameFilter?): Array<String>? = asked(file, null) { it.list(filter) }

    @JvmStatic
    fun listFiles(file: File): Array<File>? = asked(file, null) { it.listFiles() }

    @JvmStatic
    fun listFiles(file: File, filter: FilenameFilter?): Array<File>? = asked(file, null) { it.listFiles(filter) }

    @JvmStatic
    fun listFiles(file: File, filter: FileFilter?): Array<File>? = asked(file, null) { it.listFiles(filter) }

    @JvmStatic
    fun renameTo(file: File, target: File): Boolean = inside(file, false) { from -> inside(target, false) { from.renameTo(it) } }

    @JvmStatic
    fun createNewFile(file: File): Boolean = (guardFile(file) ?: file).createNewFile()

    @JvmStatic
    fun toPath(file: File): Path = (guardFile(file) ?: file).toPath()

    @JvmStatic
    fun listRoots(): Array<File>? = if (PluginTrust.callerIsTrusted()) File.listRoots() else emptyArray()

    // Temporary files, which would lie in the folder of the whole system.

    @JvmStatic
    fun createTempFile(prefix: String, suffix: String?): File = createTempFile(prefix, suffix, null)

    @JvmStatic
    fun createTempFile(prefix: String, suffix: String?, folder: File?): File =
        newTempFile(prefix, suffix ?: ".tmp", guardFile(folder) ?: ownTempFolder())

    /**
     * What `File.createTempFile` does, whose names and errors these are, but through `java.nio`. The
     * JDK's own first asks Windows how long a name may be on the drive the folder is on, and the plugin
     * sandbox (AppContainer) answers "Access is denied": no plugin could make a temporary file there.
     */
    private fun newTempFile(prefix: String, suffix: String, folder: File?): File {
        require(prefix.length >= MIN_PREFIX) { "Prefix string \"$prefix\" too short: length must be at least $MIN_PREFIX" }
        val start = File(prefix).name.take((MAX_NAME - RANDOM_DIGITS - suffix.length).coerceAtLeast(MIN_PREFIX))
        return try {
            if (folder == null) Files.createTempFile(start, suffix).toFile() else Files.createTempFile(folder.toPath(), start, suffix).toFile()
        } catch (noName: IllegalArgumentException) {
            throw IOException("Unable to create temporary file, $start...$suffix", noName)
        }
    }

    @JvmStatic
    fun createTempDir(prefix: String, suffix: String?, folder: File?): File {
        val made = createTempFile(prefix, suffix, folder)
        made.delete()
        return if (made.mkdir()) made else throw IOException("Unable to create temporary directory $made.")
    }

    @JvmStatic
    fun createTempFileOrDefault(prefix: String?, suffix: String?, folder: File?, defaults: Int, @Suppress("UNUSED_PARAMETER") marker: Any?): File =
        createTempFile(orTmp(prefix, defaults), suffix.takeIf { defaults and DEFAULT_SUFFIX == 0 }, folder.takeIf { defaults and DEFAULT_FOLDER == 0 })

    @JvmStatic
    fun createTempDirOrDefault(prefix: String?, suffix: String?, folder: File?, defaults: Int, @Suppress("UNUSED_PARAMETER") marker: Any?): File =
        createTempDir(orTmp(prefix, defaults), suffix.takeIf { defaults and DEFAULT_SUFFIX == 0 }, folder.takeIf { defaults and DEFAULT_FOLDER == 0 })

    private fun orTmp(prefix: String?, defaults: Int): String = if (prefix == null || defaults and DEFAULT_PREFIX != 0) "tmp" else prefix

    private fun ownTempFolder(): File? =
        if (PluginTrust.callerIsTrusted()) null else File(PluginFileSecurityStub.checkPath(CACHE)).apply { mkdirs() }

    // Folders of a context by name; it makes them, wherever the name leads.

    @JvmStatic
    fun getDir(context: Context, name: String?, mode: Int): File = context.getDir(requireName(name), mode)

    @JvmStatic
    fun getExternalFilesDir(context: Context, type: String?): File? = context.getExternalFilesDir(requireName(type))

    private fun requireName(name: String?): String? {
        if (name == null || ".." !in name.split('/', '\\') || PluginTrust.callerIsTrusted()) return name
        throw SecurityException("Plugin Security: '$name' leads out of the plugin's folder.")
    }

    /**
     * The same for a question, which plugins ask by the thousand (sorting a cache by age): a path that
     * reads as one in the plugin's own folder is taken at its word. Only a link could lead out of there,
     * and plugins have no way to make one.
     */
    private inline fun <T> asked(file: File, nothing: T, act: (File) -> T): T =
        if (readsAsOwn(file)) act(file) else inside(file, nothing, act)

    private fun readsAsOwn(file: File): Boolean {
        val path = file.path
        val own = if (file.javaClass == File::class.java && ".." !in path) ownFolder() else null
        return own != null && path.startsWith(own.path) && (path.length == own.path.length || path[own.path.length] == File.separatorChar)
    }

    /** What [act] says about the file, or [nothing] when it is outside. */
    private inline fun <T> inside(file: File, nothing: T, act: (File) -> T): T {
        if (PluginTrust.callerIsTrusted()) return act(file)
        val own = try {
            checkFile(file)
        } catch (_: SecurityException) {
            return nothing
        }
        return act(own)
    }

    /** What [PluginFileSecurityStub.checkPath] would answer for a place in the plugin's own folder, or `null` for all others. */
    private fun pathInOwnFolder(path: String): String? {
        val own = ownFolder() ?: return null
        val file = File(path)
        val target = (if (file.isAbsolute) file else File(own, path)).canonicalPath
        if (target != own.path && !target.startsWith(own.path + File.separatorChar)) return null
        if (!own.exists()) own.mkdirs()
        return target
    }

    private fun ownFolder(): File? {
        val plugin = ExtensionLoader.getCallingPluginName() ?: return null
        return ownFolders.getOrPut("${program()}|$plugin") { PluginFileSecurityStub.getStorageRootForPlugin(plugin) }
    }

    private fun program(): File = PluginFileSecurityStub.customBaseDir ?: PlatformPaths.appDataDir

    /** The path below [folderOfNobody], or `null` when it is not there; for a trusted plugin that is a place like any other. */
    private fun nameInFolderOfNobody(path: String): String? {
        val file = File(path).normalize()
        if (!file.startsWith(folderOfNobody) || folderOfNobody == program().normalize() || PluginTrust.callerIsTrusted()) return null
        return file.relativeTo(folderOfNobody).path
    }
}
