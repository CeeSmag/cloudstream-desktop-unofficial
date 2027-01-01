package sidecar.settingsui

import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.nio.file.Files
import java.nio.file.Path
import java.util.Collections
import java.util.concurrent.CountDownLatch
import kotlin.concurrent.thread
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class DrawingLibraryTest {
    @TempDir
    lateinit var folder: File

    private val root: Path get() = folder.toPath()
    private val library = ByteArray(400_000) { (it % 251).toByte() }
    private val files = listOf("draw.dll", "letters.dat")

    private fun packed(name: String): InputStream = when (name) {
        "draw.dll" -> library.inputStream()
        "letters.dat" -> "letters".byteInputStream()
        "draw.dll.sha256" -> "ab12cd34\n".byteInputStream()
        else -> throw IOException("no $name")
    }

    private fun namesIn(path: Path) = Files.list(path).use { names -> names.map { it.fileName.toString() }.sorted().toList() }

    @Test
    fun filesGoIntoAFolderNamedAfterTheBuildAndAreUnpackedOnce() {
        val first = DrawingLibrary.unpack(root, "draw.dll", files, ::packed)
        assertEquals("ab12cd34", first.fileName.toString())
        assertContentEquals(library, Files.readAllBytes(first.resolve("draw.dll")))
        val again = DrawingLibrary.unpack(root, "draw.dll", files) { name ->
            if (name.endsWith(".sha256")) packed(name) else error("$name is there already")
        }
        assertEquals(first, again)
        assertEquals(files.sorted(), namesIn(first))
    }

    @Test
    fun aBuildNameThatCouldLeaveTheFolderIsRefused() {
        for (name in listOf("", "../outside", "a/b", "c:x")) {
            assertFailsWith<IllegalArgumentException> {
                DrawingLibrary.unpack(root, "draw.dll", files) { if (it.endsWith(".sha256")) name.byteInputStream() else packed(it) }
            }
        }
        assertEquals(emptyList(), namesIn(root))
    }

    @Test
    fun aFileThatCannotBeUnpackedLeavesNothingHalfDone() {
        assertFailsWith<IOException> { DrawingLibrary.unpack(root, "draw.dll", listOf("draw.dll", "missing.dat"), ::packed) }
        assertEquals(listOf("draw.dll"), namesIn(root.resolve("ab12cd34")))
    }

    /** Windows lets nobody near a file while it is being replaced, so the faster process's file has to stay. */
    @Test
    fun raceAFileThatAppearsWhileUnpackingIsNotReplaced() {
        val place = Files.createDirectories(root.resolve("ab12cd34")).resolve("draw.dll")
        val faster = "the faster one's".toByteArray()
        DrawingLibrary.unpack(root, "draw.dll", files) { name ->
            if (name == "draw.dll") Files.write(place, faster)
            packed(name)
        }
        assertContentEquals(faster, Files.readAllBytes(place))
        assertEquals(files.sorted(), namesIn(place.parent))
    }

    /** Every plugin has its own process and they start together; nobody may ever see half a file. */
    @Test
    fun raceManyUnpackAtOnceAndNobodySeesHalfAFile() {
        repeat(20) { round ->
            val place = Files.createDirectory(root.resolve("round$round"))
            val start = CountDownLatch(1)
            val problems = Collections.synchronizedList(ArrayList<String>())
            val workers = List(8) {
                thread(isDaemon = true) {
                    start.await()
                    try {
                        val unpacked = DrawingLibrary.unpack(place, "draw.dll", files, ::packed)
                        val size = Files.size(unpacked.resolve("draw.dll"))
                        if (size != library.size.toLong()) problems += "saw $size bytes"
                    } catch (mistake: Exception) {
                        problems += mistake.toString()
                    }
                }
            }
            start.countDown()
            workers.forEach { it.join(10_000) }
            assertTrue(problems.isEmpty(), "round $round: $problems")
            assertEquals(files.sorted(), namesIn(place.resolve("ab12cd34")))
        }
    }
}
