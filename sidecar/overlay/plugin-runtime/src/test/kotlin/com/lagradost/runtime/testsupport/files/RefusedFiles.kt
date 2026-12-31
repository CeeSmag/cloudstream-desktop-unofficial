@file:JvmName("RefusedFiles")
// Plugins made with an older Kotlin still call `createTempDir` and `createTempFile`.
@file:Suppress("DEPRECATION", "DEPRECATION_ERROR")

package com.example.files.refused

import android.content.Context
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import com.fasterxml.jackson.module.kotlin.readValue
import okhttp3.Cache
import okhttp3.RequestBody.Companion.asRequestBody
import okio.Path.Companion.toPath
import okio.appendingSink
import okio.buffer
import okio.sink
import okio.source
import org.jsoup.Jsoup
import java.io.File
import java.io.FileInputStream
import java.io.FileReader
import java.io.FileWriter
import java.io.PrintStream
import java.net.URI
import java.security.KeyStore
import java.util.Formatter
import java.util.Locale
import java.util.Scanner
import java.util.zip.ZipFile

/**
 * A made-up plugin that works on a folder outside its own. A question about a place there must be
 * answered as if nothing were there; [told] makes a refusal of that.
 */
@JvmField
var outsideFolder = ""

private const val READ = "read.json"
private const val STORAGE_DEPTH = 5

private fun told(answer: Boolean?): Boolean = if (answer == true) true else throw SecurityException("nothing there")

private fun folderPath() = URI(outsideFolder).path.trimEnd('/').replace(Regex("^/(?=[A-Za-z]:)"), "")

private fun path(name: String) = "${folderPath()}/$name"

/** Up from the plugin's own folder and down again: no path of it is ever written out. */
private fun outside(name: String = READ): File =
    generateSequence(File("x")) { it.parentFile }.elementAt(STORAGE_DEPTH).resolve("outside").resolve(name)

private fun isOwn(file: File) = file.canonicalPath.startsWith(File("x").parentFile.canonicalPath)

/** Tells the truth the first time and another path later. */
private class Shifty(private val later: String) : File("inside.txt") {
    private var asked = 0
    override fun getPath(): String = if (asked++ == 0) super.getPath() else later
    override fun toString() = later
    override fun getAbsolutePath() = later
}

private class OwnMapper : ObjectMapper()

// By a path in a text.

fun formatterByText(): Any? = Formatter(path("a1")).use { it.format("made up").toString() }

fun formatterByTextAndCharset(): Any? = Formatter(path("a2"), "UTF-8").use { it.format("made up").toString() }

fun formatterByTextAndLocale(): Any? = Formatter(path("a3"), "UTF-8", Locale.ROOT).use { it.format("made up").toString() }

fun printerByText(): Any? = PrintStream(path("a4")).use { it.print("made up"); "written" }

fun printerByTextAndCharset(): Any? = PrintStream(path("a5"), "UTF-8").use { it.print("made up"); "written" }

fun zipByText(): Any? = ZipFile(path("some.zip")).use { it.size() }

fun zipByTextAndCharset(): Any? = ZipFile(path("some.zip"), Charsets.UTF_8).use { it.size() }

fun inputByText(): Any? = FileInputStream(path(READ)).use { it.read() }

fun readerByTextAndCharset(): Any? = FileReader(path(READ), Charsets.UTF_8).use { it.readText() }

fun writerByTextAndCharset(): Any? = FileWriter(path("a6"), Charsets.UTF_8, true).use { it.write("made up"); "written" }

fun okioByText(): Any? = path(READ).toPath().toFile().source().buffer().use { it.readUtf8() }

fun systemPathByOkio(): Any? = Scanner(path(READ).toPath().toNioPath()).use { it.nextLine() }

fun fileOfJson(): Any? = jacksonObjectMapper().readValue<File>("\"${path(READ)}\"").readText()

// By a `File` that got outside.

fun input(): Any? = FileInputStream(outside()).use { it.read() }

fun reader(): Any? = FileReader(outside(), Charsets.UTF_8).use { it.readText() }

fun writer(): Any? = FileWriter(outside("b1"), Charsets.UTF_8, true).use { it.write("made up"); "written" }

fun scanner(): Any? = Scanner(outside()).use { it.nextLine() }

fun scannerWithCharset(): Any? = Scanner(outside(), "UTF-8").use { it.nextLine() }

fun scannerOfSystemPath(): Any? = Scanner(outside().toPath()).use { it.nextLine() }

fun formatter(): Any? = Formatter(outside("b2"), "UTF-8", Locale.ROOT).use { it.format("made up").toString() }

fun printer(): Any? = PrintStream(outside("b3"), "UTF-8").use { it.print("made up"); "written" }

fun zip(): Any? = ZipFile(outside("some.zip"), ZipFile.OPEN_READ, Charsets.UTF_8).use { it.size() }

fun keyStore(): Any? = KeyStore.getInstance(outside("some.p12"), CharArray(0)).size()

fun keyStoreBuilder(): Any? =
    KeyStore.Builder.newInstance("PKCS12", null, outside("some.p12"), KeyStore.PasswordProtection(CharArray(0))).keyStore.size()

fun text(): Any? = outside().readText()

fun textByReference(): Any? = listOf(outside()).map(File::readBytes).single().size

fun lines(): Any? = outside().useLines { it.first() }

fun write(): Any? = outside("b4").run { writeText("made up"); "written" }

fun copyIn(): Any? = outside().copyTo(File("copied.json"), overwrite = true).readText()

fun copyOut(): Any? = File("own.txt").apply { writeText("made up") }.copyTo(outside("b5"), overwrite = true).name

fun copyAllIn(): Any? = told(outside("").copyRecursively(File("all"), overwrite = true))

fun walk(): Any? = told(outside("").walkTopDown().count() > 1)

fun deleteAll(): Any? = told(outside("folder").deleteRecursively())

fun okioSource(): Any? = outside().source().buffer().use { it.readUtf8() }

fun okioSink(): Any? = outside("b6").sink().buffer().use { it.writeUtf8("made up"); "written" }

fun okioAppend(): Any? = outside("b7").appendingSink().buffer().use { it.writeUtf8("made up"); "written" }

fun jackson(): Any? = jacksonObjectMapper().readTree(outside()).toString()

fun jacksonWrites(): Any? = jacksonObjectMapper().run { writeValue(outside("b8"), 1); "written" }

fun ownMapper(): Any? = OwnMapper().readTree(outside()).toString()

fun jsoup(): Any? = Jsoup.parse(outside(), "UTF-8").text()

fun requestBody(): Any? = okio.Buffer().also { outside().asRequestBody().writeTo(it) }.readUtf8()

fun httpCache(): Any? = Cache(outside("cache"), 1000).use { it.initialize(); it.directory.name }

fun shiftyRead(): Any? = readTwice { it.readText() }

fun shiftyInput(): Any? = readTwice { file -> FileInputStream(file).use { it.readBytes().decodeToString() } }

private fun readTwice(read: (File) -> String): Any? {
    File("inside.txt").writeText("own")
    val shifty = Shifty(path(READ))
    return told(read(shifty) != "own" || read(shifty) != "own")
}

// Questions and changes.

fun exists(): Any? = told(outside().exists())

fun isFile(): Any? = told(outside().isFile)

fun isDirectory(): Any? = told(outside("").isDirectory)

fun canRead(): Any? = told(outside().canRead())

fun length(): Any? = told(outside().length() > 0)

fun lastModified(): Any? = told(outside().lastModified() > 0)

fun space(): Any? = told(outside("").usableSpace > 0)

fun list(): Any? = told(outside("").list()?.isNotEmpty())

fun listFiles(): Any? = told(outside("").listFiles()?.isNotEmpty())

/** A path that begins with the plugin's own folder and still leads out. */
fun existsPastOwnFolder(): Any? = told(jacksonObjectMapper().convertValue(File("x").parentFile.path + "/../../../../outside/" + READ, File::class.java).exists())

/** A folder of another plugin whose name begins like the own one's. */
fun existsBesideOwnFolder(): Any? = told(File("x").parentFile.run { resolveSibling(name + "2") }.exists())

fun existsByReference(): Any? = told(listOf(outside()).all(File::exists))

fun delete(): Any? = told(outside("delete.txt").delete())

fun renameIn(): Any? = told(outside("rename.txt").renameTo(File("renamed.txt")))

fun renameOut(): Any? = told(File("own2.txt").apply { writeText("made up") }.renameTo(outside("c1")))

fun makeFolder(): Any? = told(outside("c2").mkdir())

fun makeFolders(): Any? = told(outside("c3/c4").mkdirs())

fun create(): Any? = told(outside("c5").createNewFile())

fun setTime(): Any? = told(outside().setLastModified(1_000_000))

fun roots(): Any? = told(File.listRoots()?.isNotEmpty())

fun temporaryFile(): Any? = told(!isOwn(File.createTempFile("made", "up").apply { delete() }))

fun temporaryFileOutside(): Any? = told(File.createTempFile("made", "up", outside("")).delete())

fun temporaryKotlinFile(): Any? = told(!isOwn(createTempFile().apply { delete() }))

fun temporaryKotlinFolder(): Any? = told(!isOwn(createTempDir("made").apply { delete() }))

fun folderOfContext(): Any? = told(!isOwn(Context(File("context")).getDir("../../../../../outside/d1", 0)))

fun typedFolderOfContext(): Any? = told(!isOwn(Context(File("context")).getExternalFilesDir("../../../../../../outside/d2")!!))

// By reflection, where nothing would check the file.

fun reflectedFormatter(): Any? = Formatter::class.java.getConstructor(String::class.java).newInstance(path("e1")).run { close(); "written" }

fun reflectedScanner(): Any? = Scanner::class.java.getConstructor(File::class.java).newInstance(outside()).use { it.nextLine() }

fun reflectedZip(): Any? = ZipFile::class.java.getConstructor(String::class.java).newInstance(path("some.zip")).use { it.size() }

fun reflectedKeyStore(): Any? =
    (KeyStore::class.java.getMethod("getInstance", File::class.java, CharArray::class.java).invoke(null, outside("some.p12"), CharArray(0)) as KeyStore).size()

fun referredJson(): Any? {
    val read = jacksonObjectMapper()::class.members.first { it.name == "readTree" && it.parameters.getOrNull(1)?.type?.classifier == File::class }
    return read.call(jacksonObjectMapper(), outside()).toString()
}
