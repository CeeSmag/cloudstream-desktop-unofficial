package com.lagradost.runtime.library

import java.io.BufferedOutputStream
import java.io.File
import java.time.LocalDateTime
import java.util.TreeMap
import java.util.jar.JarFile
import java.util.zip.CRC32
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream

/**
 * A step of the build: makes the two JARs the sidecar is shipped as out of the hundred on the class
 * path it is started with, so that a plugin's process need not do all this at every start.
 *
 * - The guards of [LibraryGuards] are put into the library classes, and [LibraryGuards.SEALS] tells the
 *   program what the JARs with them look like.
 * - `ui.jar` holds what only a settings screen needs, `main.jar` the rest. Of a class that comes twice
 *   the first one counts, as on the class path.
 * - What only debuggers read is left out ([DebugTrimmer]). Licences and notices are kept, by library,
 *   with a list of the libraries.
 * - Native libraries for this kind of PC lie in `native`, in the app's own folder. Otherwise each process
 *   unpacks them into a folder plugins may write to, and loads them from there.
 *
 * The entries are not compressed: the packages the app is shipped as compress them better together.
 */
object LibraryPacker {

    private const val MAIN = "main.jar"
    private const val UI = "ui.jar"

    /** Compose and Skia; a library that is not named here is in `main.jar`, which always works. */
    private val UI_LIBRARIES = listOf(
        "animation", "desktop", "foundation", "jbr", "lifecycle", "material", "navigationevent",
        "runtime-desktop", "runtime-retain", "runtime-saveable", "savedstate", "skiko", "ui",
    ).map { "$it-" } + "material3-"

    private const val SERVICES = "META-INF/services/"
    private const val LICENCES = "META-INF/licences"
    private val LICENCE = Regex("(?i).*(licen[cs]e|notice|copying|copyright)[^/]*(?<!\\.class)")
    private val LEFT_OUT = Regex("""META-INF/(MANIFEST\.MF|INDEX\.LIST|[^/]+\.(SF|RSA|DSA)|(maven|proguard|native-image|com\.android\.tools)/.*)|(.*/)?module-info\.class""")
    private val NATIVE = Regex("""(META-INF/native|org/sqlite/native)/.*|(lib)?skiko-[^/]*|icudtl\.dat""")

    /** `LibraryPacker <folder>`: writes `lib` and `native` there. */
    @JvmStatic
    fun main(arguments: Array<String>) {
        val classPath = System.getProperty("java.class.path").split(File.pathSeparator).map(::File).filter(File::exists)
        val missing = pack(classPath, File(arguments.single()))
        check(missing.isEmpty()) { "no library has $missing, which should get guards" }
    }

    /**
     * Gives the classes that should get guards but are in no library.
     *
     * @throws IllegalStateException when a class to guard is not what was reviewed
     */
    fun pack(classPath: List<File>, home: File): Set<String> {
        val libraries = File(home, "lib").apply { mkdirs() }
        val natives = File(home, "native").apply { mkdirs() }
        val (main, ui) = listOf(MAIN, UI).map { File(libraries, it) }
        val missing = jar(main).use { mainJar -> jar(ui).use { uiJar -> Packing(mainJar, uiJar, natives).run(classPath) } }
        File(libraries, LibraryGuards.SEALS).writeText(listOf(main, ui).joinToString("\n") { checkNotNull(LibrarySeal.of(it)) })
        return missing
    }

    private fun jar(file: File) = ZipOutputStream(BufferedOutputStream(file.outputStream(), BUFFER_BYTES))

    private class Packing(private val main: ZipOutputStream, private val ui: ZipOutputStream, private val natives: File) {
        private val weavers = LibraryGuards.weavers()
        private val seen = HashSet<String>()
        private val services = TreeMap<String, LinkedHashSet<String>>()
        private val unguarded = weavers.keys.toMutableSet()

        fun run(classPath: List<File>): Set<String> {
            for (place in classPath) {
                val library = place.nameWithoutExtension
                val target = if (UI_LIBRARIES.any(place.name::startsWith)) ui else main
                if (place.isDirectory) readFolder(place) { name, bytes -> add(library, target, name, bytes) }
                else readJar(place) { name, bytes -> add(library, target, name, bytes) }
            }
            for ((name, lines) in services) put(main, name, lines.joinToString("\n").toByteArray())
            put(main, "$LICENCES/libraries.txt", classPath.joinToString("\n") { it.name }.toByteArray())
            return unguarded
        }

        private fun add(library: String, target: ZipOutputStream, name: String, bytes: ByteArray) {
            when {
                LICENCE.matches(name) -> put(target, "$LICENCES/$library/${name.removePrefix("META-INF/")}", bytes)
                LEFT_OUT.matches(name) -> Unit
                name.startsWith(SERVICES) -> services.getOrPut(name, ::LinkedHashSet) += providersIn(bytes)
                NATIVE.matches(name) -> if (isForThisPc(name)) File(natives, name.substringAfterLast('/')).writeBytes(bytes)
                !seen.add(name) -> Unit
                name.endsWith(".class") -> put(target, name, readyClass(name, bytes))
                else -> put(target, name, bytes)
            }
        }

        private fun readyClass(path: String, bytes: ByteArray): ByteArray {
            val name = path.removeSuffix(".class").replace('/', '.')
            val trimmed = DebugTrimmer.trim(bytes)
            val weaver = weavers[name] ?: return trimmed
            unguarded -= name
            return weaver.apply(trimmed)
        }

        private fun put(target: ZipOutputStream, name: String, bytes: ByteArray) {
            val entry = ZipEntry(name).apply {
                timeLocal = NO_TIME // the same input gives the same JAR
                method = ZipEntry.STORED
                size = bytes.size.toLong()
                crc = checksumOf(bytes)
            }
            target.putNextEntry(entry)
            target.write(bytes)
            target.closeEntry()
        }
    }

    private fun checksumOf(bytes: ByteArray) = CRC32().apply { update(bytes) }.value

    private fun providersIn(list: ByteArray) =
        list.decodeToString().lineSequence().map { it.substringBefore('#').trim() }.filter { it.isNotEmpty() }

    /** A library made for several versions of Java gives its classes for the one the app comes with. */
    private fun readJar(file: File, add: (String, ByteArray) -> Unit) =
        JarFile(file, false, ZipFile.OPEN_READ, Runtime.version()).use { jar ->
            for (entry in jar.versionedStream().filter { !it.isDirectory }) add(entry.name, jar.getInputStream(entry).use { it.readBytes() })
        }

    private fun readFolder(folder: File, add: (String, ByteArray) -> Unit) =
        folder.walk().filter { it.isFile }.forEach { add(it.relativeTo(folder).invariantSeparatorsPath, it.readBytes()) }

    /** Most have the kind of PC in the file's name, SQLite in the folders above it; the texts of Skiko's are for Windows only. */
    private fun isForThisPc(name: String): Boolean {
        val system = System.getProperty("os.name").lowercase().let { if (it.startsWith("windows")) "windows" else if (it.startsWith("mac")) "macos|osx" else "linux" }
        val processor = if (System.getProperty("os.arch") in listOf("aarch64", "arm64")) "aarch64|aarch_64|arm64" else "x86_64|x64"
        return name == "icudtl.dat" || Regex("(?i).*[/-]($system)[/-]($processor)[/.].*(?<!\\.sha256)").matches(name)
    }

    private const val BUFFER_BYTES = 1 shl 16
    private val NO_TIME = LocalDateTime.of(1980, 1, 1, 0, 0)
}
