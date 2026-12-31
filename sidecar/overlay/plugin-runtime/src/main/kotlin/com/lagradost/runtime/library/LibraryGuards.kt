package com.lagradost.runtime.library

import com.lagradost.common.logging.AppLogger
import java.io.File
import java.net.URLClassLoader
import java.util.function.UnaryOperator

/**
 * The guard of `java.lang.reflect`, inside the libraries that plugins share with the app.
 *
 * A script engine or a JSON library calls constructors, methods and fields on behalf of whoever asks
 * it, so what a plugin may not do itself it could have done for it. There is one place all those ways
 * end in: the reflective call inside the library. Each one gets a check ([LibraryCallGuard]) in front
 * of it, in the classes of [GUARDED_PACKAGES]. [LibraryPacker] puts them in when the app is built.
 *
 * Before the first untrusted plugin loads, [requireInstalled] holds the libraries this process runs with
 * against those the build made, and refuses unless they are the very same: none changed, swapped, added
 * or missing. That proof is worth as much as the folder the libraries and their list lie in: the
 * program's own, where no sandboxed plugin can write. Stateless but for the answer, which is found once.
 */
object LibraryGuards {

    /** Beside the libraries: the [LibrarySeal] of each, in the order of the class path. */
    const val SEALS = "library-seals"

    /** What is not as it was built; null when all guards are in place. */
    private val gap: String? by lazy { findGap(classPathOf(LibraryGuards::class.java.classLoader)) }

    /** Name of each guarded class -> what puts its guards in. */
    @JvmStatic
    fun weavers(): Map<String, UnaryOperator<ByteArray>> {
        val weavers = HashMap<String, UnaryOperator<ByteArray>>()
        for (group in GUARDED_PACKAGES) for (type in group.classes) {
            weavers["${group.name}.${type.name}"] = UnaryOperator { LibraryWeaver.weave(it, type) }
        }
        return weavers
    }

    @JvmStatic
    fun isInstalled(): Boolean = gap == null

    /** @throws SecurityException when the libraries are not guarded */
    fun requireInstalled() {
        val gap = gap ?: return
        AppLogger.e("Plugin Security: untrusted plugins will not load: $gap")
        throw SecurityException("Plugin Security: the guards inside the shared libraries are not in place, so only trusted plugins can be loaded.")
    }

    internal fun findGap(classPath: List<File>): String? {
        val list = classPath.map { it.absoluteFile.resolveSibling(SEALS) }.distinct().singleOrNull(File::isFile)
            ?: return "the libraries were not packed with guards"
        val built = list.readLines()
        if (classPath.map(LibrarySeal::of) == built) return null
        val (names, expected) = classPath.map(File::getName) to built.map { it.substringBefore(' ') }
        if (names != expected) return "the libraries are $names and should be $expected"
        return "${classPath.filter { LibrarySeal.of(it) !in built }.map(File::getName)} is not as it was built"
    }

    /** The program's own loader has no list of its places; tests run the program in one that has. */
    private fun classPathOf(loader: ClassLoader): List<File> =
        if (loader is URLClassLoader) loader.urLs.map { File(it.toURI()) }
        else System.getProperty("java.class.path").split(File.pathSeparator).map(::File)
}
