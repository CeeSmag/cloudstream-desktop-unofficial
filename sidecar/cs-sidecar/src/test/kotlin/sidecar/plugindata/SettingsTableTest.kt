package sidecar.plugindata

import org.junit.jupiter.api.io.TempDir
import java.io.File
import java.io.RandomAccessFile
import java.sql.DriverManager
import java.sql.SQLException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

/** Which failures of the real SQLite mean that nothing can be saved, and which must not pass for that. */
class SettingsTableTest {

    @TempDir
    lateinit var folder: File

    private val file get() = File(folder, "cloudstream.db")
    private val table get() = SettingsTable(file)

    @Test
    fun `a file that is no database holds nothing`() {
        file.writeText("this is no table at all, ".repeat(100))
        assertEquals(emptyMap(), table.read())
    }

    /** The first page, with the names of the tables, stays whole: the damage shows only while the rows are read. */
    @Test
    fun `a damaged table holds nothing`() {
        table.write((0 until 200).map { StoredSetting("SampleCine_$it", "x".repeat(500)) }) { true }
        assertEquals(200, table.read().size)

        RandomAccessFile(file, "rw").use {
            it.seek(PAGE_BYTES)
            it.write(ByteArray((it.length() - PAGE_BYTES).toInt()) { 0x5a })
        }
        assertEquals(emptyMap(), table.read())
    }

    /** Taken for an empty table, the settings would stay behind without a word. */
    @Test
    fun `any other failure is passed on`() {
        DriverManager.getConnection("jdbc:sqlite:${file.absolutePath}").use { made ->
            made.createStatement().use { it.execute("CREATE TABLE KeyValueStore (other TEXT)") }
        }
        assertFailsWith<SQLException> { table.read() }
    }

    private companion object {
        const val PAGE_BYTES = 4096L
    }
}
