@file:JvmName("OrdinaryFiles")
// Plugins made with an older Kotlin still call `createTempDir` and `createTempFile`.
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

package com.example.files.ordinary

import android.content.Context
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import com.fasterxml.jackson.module.kotlin.readValue
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import okhttp3.Cache
import okhttp3.OkHttpClient
import okhttp3.RequestBody.Companion.asRequestBody
import okio.buffer
import okio.sink
import okio.source
import org.jsoup.Jsoup
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.FileReader
import java.io.FileWriter
import java.io.IOException
import java.io.PrintStream
import java.util.Formatter
import java.util.Properties
import java.util.Scanner
import java.util.zip.GZIPInputStream
import java.util.zip.GZIPOutputStream
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream

/** A made-up plugin that keeps files in its own folder and in those of its context, as plugins do. */
private fun folder(name: String) = File(name).apply { deleteRecursively(); mkdirs() }

fun textAndBytes(): Boolean {
    val file = File(folder("t1"), "a.txt")
    file.writeText("one\ntwo\n")
    file.appendText("three")
    val copy = File(file.parentFile, "b.bin").apply { writeBytes(file.readBytes()) }
    return file.readLines() == listOf("one", "two", "three") && copy.length() == file.length() && copy.readText().endsWith("three") &&
        file.useLines { it.count() } == 3 && file.bufferedReader().use { it.readLine() } == "one"
}

fun questions(): Boolean {
    val file = File(folder("t2"), "a.txt")
    val before = file.exists()
    val made = file.createNewFile()
    return !before && made && file.exists() && file.isFile && !file.isDirectory && file.parentFile.isDirectory && file.canRead() && file.canWrite() &&
        file.length() == 0L && file.lastModified() > 0 && file.setLastModified(2_000_000) && file.lastModified() == 2_000_000L && !file.isHidden
}

fun changes(): Boolean {
    val folder = folder("t3")
    val file = File(folder, "a.txt").apply { writeText("a") }
    val moved = File(folder, "sub/b.txt")
    return moved.parentFile.mkdirs() && file.renameTo(moved) && !file.exists() && moved.readText() == "a" &&
        moved.copyTo(File(folder, "c.txt")).exists() && moved.delete() && !moved.delete() && folder.deleteRecursively() && !folder.exists()
}

fun listing(): Boolean {
    val folder = folder("t4")
    for (name in listOf("b", "a", "c")) File(folder, "$name.txt").writeText(name)
    File(folder, "sub").mkdir()
    return folder.list()!!.size == 4 && folder.listFiles()!!.filter(File::isFile).map { it.name }.sorted() == listOf("a.txt", "b.txt", "c.txt") &&
        folder.walkTopDown().filter { it.isFile }.map { it.readText() }.toSet() == setOf("a", "b", "c") && File(folder, "none").listFiles() == null
}

/** Keeps the newest few of a folder, as a cache does. */
fun cacheOfAFewFiles(): Boolean {
    val folder = folder("t5")
    repeat(6) { number -> File(folder, "$number.json").apply { writeText("$number"); setLastModified(1_000_000L * (number + 1)) } }
    folder.listFiles().orEmpty().sortedByDescending(File::lastModified).drop(2).forEach { it.delete() }
    return folder.listFiles().orEmpty().map { it.nameWithoutExtension }.toSet() == setOf("4", "5")
}

fun streams(): Boolean {
    val file = File(folder("t6"), "a.gz")
    GZIPOutputStream(FileOutputStream(file)).use { it.write("hello".toByteArray()) }
    FileOutputStream(File(file.parentFile, "log"), true).use { it.write(1) }
    FileOutputStream(File(file.parentFile, "log").path, true).use { it.write(2) }
    return GZIPInputStream(FileInputStream(file)).use { it.readBytes() }.decodeToString() == "hello" && File(file.parentFile, "log").readBytes().size == 2
}

fun readersAndWriters(): Boolean {
    val file = File(folder("t7"), "a.txt")
    FileWriter(file).use { it.write("one ") }
    FileWriter(file, true).use { it.write("two ") }
    FileWriter(file.path, Charsets.UTF_8, true).use { it.write("three") }
    return FileReader(file).use { it.readText() } == "one two three" && FileReader(file, Charsets.UTF_8).use { it.readText() }.length == 13 &&
        Scanner(file).use { scanner -> generateSequence { if (scanner.hasNext()) scanner.next() else null }.toList() }.size == 3
}

fun printers(): Boolean {
    val folder = folder("t8")
    PrintStream(File(folder, "a"), "UTF-8").use { it.print("a") }
    PrintStream(File(folder, "b").path).use { it.print("b") }
    Formatter(File(folder, "c")).use { it.format("%03d", 7) }
    Formatter(File(folder, "d").path, "UTF-8").use { it.format("%s", "d") }
    return folder.listFiles()!!.sorted().joinToString("") { it.readText() } == "ab007d" && Formatter().format("%d", 1).toString() == "1"
}

fun archives(): Boolean {
    val file = File(folder("t9"), "a.zip")
    ZipOutputStream(FileOutputStream(file)).use { zip ->
        zip.putNextEntry(ZipEntry("x.txt"))
        zip.write("x".toByteArray())
    }
    return ZipFile(file).use { zip -> zip.getInputStream(zip.getEntry("x.txt")).readBytes().decodeToString() } == "x" &&
        ZipFile(file.path).use { it.size() } == 1 && ZipFile(file, ZipFile.OPEN_READ, Charsets.UTF_8).use { it.size() } == 1
}

fun settings(): Boolean {
    val file = File(folder("t10"), "a.properties")
    FileOutputStream(file).use { Properties().apply { setProperty("k", "v") }.store(it, null) }
    return FileInputStream(file).use { Properties().apply { load(it) } }.getProperty("k") == "v"
}

data class Kept(val name: String, val count: Int)

fun json(): Boolean {
    val file = File(folder("t11"), "a.json")
    val mapper = jacksonObjectMapper()
    mapper.writeValue(file, listOf(Kept("a", 1)))
    return mapper.readValue<List<Kept>>(file) == listOf(Kept("a", 1)) && mapper.readTree(file).size() == 1
}

fun page(): Boolean {
    val file = File(folder("t12"), "a.html").apply { writeText("<p>hello</p>") }
    return Jsoup.parse(file, "UTF-8").select("p").text() == "hello" && Jsoup.parse(file, "UTF-8", "https://example.test/").baseUri().startsWith("https")
}

fun okio(): Boolean {
    val file = File(folder("t13"), "a.bin")
    file.sink().buffer().use { it.writeUtf8("hello") }
    return file.source().buffer().use { it.readUtf8() } == "hello" && file.asRequestBody().contentLength() == 5L
}

fun httpCache(): Boolean {
    val client = OkHttpClient.Builder().cache(Cache(Context(File("context")).cacheDir, 1_000_000)).build()
    return client.cache!!.use {
        it.initialize()
        it.directory.isDirectory
    }
}

fun foldersOfContext(): Boolean = foldersOf(Context(File("context")))

/** One that was made without the plugin's folder; the plugin still finds its own files there again. */
fun foldersOfPlainContext(): Boolean = foldersOf(Context())

private fun foldersOf(context: Context): Boolean {
    val file = File(context.filesDir, "a.txt").apply { writeText("a") }
    File(context.cacheDir, "deep/b.txt").apply { parentFile.mkdirs() }.writeText("b")
    val dir = context.getDir("covers", 0)
    File(dir, "c.txt").writeText("c")
    context.getExternalFilesDir("Pictures")!!.resolve("d.txt").writeText("d")
    return context.filesDir.listFiles()!!.any { it.name == "a.txt" } && file.exists() && context.cacheDir.walk().any { it.name == "b.txt" } &&
        context.getDir("covers", 0).list()!!.toList() == listOf("c.txt") && File(context.getDatabasePath("x.db").path).name == "x.db"
}

fun temporary(): Boolean {
    val file = File.createTempFile("made", ".up").apply { writeText("a"); deleteOnExit() }
    val inFolder = File.createTempFile("made", null, folder("t14"))
    val folder = createTempDir("made", "up")
    val byKotlin = createTempFile(suffix = ".x")
    val made = listOf(file, inFolder, folder, byKotlin)
    return made.all { it.exists() } && folder.isDirectory && byKotlin.name.endsWith(".x") && made.all { it.deleteRecursively() }
}

/** Names as the JDK makes them: only the last part of the prefix, and cut where a system has no room for more. */
fun temporaryNames(): Boolean {
    val folder = folder("t16")
    val plain = File.createTempFile("some/where/made", null, folder)
    val long = File.createTempFile("n".repeat(300), ".tail", folder)
    return Regex("made\\d+\\.tmp").matches(plain.name) && Regex("n{200,}\\d+\\.tail").matches(long.name) &&
        folder.list()!!.size == 2 && folder.deleteRecursively()
}

/** The errors of the JDK, which a plugin may count on. */
fun temporaryNamesThatDoNotDo(): Boolean =
    runCatching { File.createTempFile("ab", ".up") }.exceptionOrNull() is IllegalArgumentException &&
        runCatching { File.createTempFile("made", "/up") }.exceptionOrNull() is IOException &&
        runCatching { File.createTempFile("made", ".up", File("not", "there")) }.exceptionOrNull() is IOException

/** Only talks about places; none is looked at. */
fun paths(): Boolean {
    val file = File("folder", "a.b.txt")
    val none: String? = null
    return file.extension == "txt" && file.nameWithoutExtension == "a.b" && file.parentFile.name == "folder" && file.isAbsolute &&
        file.resolveSibling("c").name == "c" && file.relativeTo(file.parentFile).path == "a.b.txt" && file.parentFile.parentFile.parentFile.name.isNotEmpty() &&
        File(none, "x").name == "x" && file.startsWith(file.parentFile) && file.canonicalFile == File(file.canonicalPath) && file.toURI().scheme == "file" &&
        file == File("folder/a.b.txt") && file > File("folder/a") && file.toString() == file.path
}

/** Locals of every size around a call that is checked, in a loop, a `try` and a coroutine. */
fun amongOtherValues(): Boolean {
    val folder = folder("t15")
    var sum = 0L
    var half = 0.5
    val names = arrayOf("a", "b")
    for ((index, name) in names.withIndex()) {
        val before = sum
        try {
            File(folder, name).copyTo(File(folder, "none"), true, 1024)
        } catch (missing: NoSuchFileException) {
            sum = before + index + 1
        }
        File(folder, name).writeText(name, Charsets.UTF_8)
        half += File(folder, name).length()
    }
    val read = runBlocking {
        val file = File(folder, "a")
        delay(1)
        val text = file.readText()
        delay(1)
        text + file.name + sum
    }
    return sum == 3L && half == 2.5 && read == "aa3"
}

/** The plugin's own functions may talk about any place. */
private class Shelf(val folder: File) {
    fun sibling(other: File, number: Long, vararg more: File) = other.resolveSibling("$number${more.size}")
    companion object { fun of(file: File) = Shelf(file.parentFile) }
}

fun ownFunctions(): Boolean = Shelf.of(File("x").parentFile).run { sibling(folder, 7, folder, folder).name == "72" }
