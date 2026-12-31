package sidecar.plugindata

import sidecar.SidecarLog
import java.io.File
import java.sql.Connection
import java.sql.DriverManager
import java.sql.SQLException

/** One stored setting on its way. */
internal data class StoredSetting(
    val key: String,
    val value: String,
    /** Where it comes from it is, or may be, another plugin's too: it only goes where there is nothing yet. */
    val onlyIfMissing: Boolean = false,
)

/**
 * The table all plugins of a data folder keep their settings in. Opened on its own, not through
 * `DatabaseFactory`: what is written here must be on the disk before the other copy is deleted, and what
 * is deleted must not stay readable in the file.
 */
internal class SettingsTable(private val file: File) {
    /** Every stored setting. A file that is no table any more holds none that could be saved. */
    fun read(): Map<String, String> {
        if (!file.isFile) return emptyMap()
        return try {
            open(::rowsOf)
        } catch (failure: SQLException) {
            if (failure.errorCode !in BROKEN) throw failure
            SidecarLog.warn("the stored settings are damaged and cannot be read: SQLite error ${failure.errorCode}")
            emptyMap()
        }
    }

    private fun rowsOf(table: Connection): Map<String, String> = table.createStatement().use { ask ->
        val rows = LinkedHashMap<String, String>()
        ask.executeQuery("SELECT key, value FROM KeyValueStore ORDER BY key").use { found ->
            while (found.next()) rows[found.getString(1)] = found.getString(2)
        }
        rows
    }

    /** Writes all of [settings] or, when it fails, none. What is there already stays unless [replaces] says so. */
    fun write(settings: Collection<StoredSetting>, replaces: (StoredSetting) -> Boolean) {
        if (settings.isEmpty()) return
        file.parentFile.mkdirs()
        open { table ->
            transaction(table) {
                table.prepareStatement("INSERT OR REPLACE INTO KeyValueStore(key, value) VALUES (?, ?)").use { replace ->
                    table.prepareStatement("INSERT OR IGNORE INTO KeyValueStore(key, value) VALUES (?, ?)").use { fill ->
                        for (setting in settings) {
                            val put = if (replaces(setting)) replace else fill
                            put.setString(1, setting.key)
                            put.setString(2, setting.value)
                            put.executeUpdate()
                        }
                    }
                }
            }
            tidy(table)
        }
    }

    fun delete(keys: Collection<String>) {
        if (keys.isEmpty() || !file.isFile) return
        open { table ->
            transaction(table) {
                table.prepareStatement("DELETE FROM KeyValueStore WHERE key = ?").use { delete ->
                    for (key in keys) {
                        delete.setString(1, key)
                        delete.executeUpdate()
                    }
                }
            }
            tidy(table)
        }
    }

    private fun transaction(table: Connection, work: () -> Unit) {
        table.autoCommit = false
        try {
            work()
            table.commit()
        } catch (failure: Exception) {
            table.rollback()
            throw failure
        } finally {
            table.autoCommit = true
        }
    }

    /** Empties the log beside the table, where old values would stay. Another process may hold it a moment. */
    private fun tidy(table: Connection) {
        repeat(TIDY_ATTEMPTS) {
            val isBusy = table.createStatement().use { ask ->
                ask.executeQuery("PRAGMA wal_checkpoint(TRUNCATE)").use { it.next() && it.getInt(1) != 0 }
            }
            if (!isBusy) return
            Thread.sleep(TIDY_PAUSE_MS)
        }
        SidecarLog.info("the log of the stored settings is in use; it is emptied later")
    }

    private fun <T> open(work: (Connection) -> T): T =
        DriverManager.getConnection("jdbc:sqlite:${file.absolutePath}").use { table ->
            table.createStatement().use { set -> OPTIONS.forEach { set.execute(it) } }
            work(table)
        }

    private companion object {
        const val TIDY_ATTEMPTS = 10
        const val TIDY_PAUSE_MS = 50L

        /** SQLite's numbers for a damaged file (`SQLITE_CORRUPT`, of whatever kind) and for no database at all (`SQLITE_NOTADB`). */
        val BROKEN = setOf(11, 26)

        /** The table is made as `common`'s `DesktopDatabase` makes it. */
        val OPTIONS = listOf(
            "PRAGMA busy_timeout = 30000",
            "PRAGMA trusted_schema = OFF",
            "PRAGMA journal_mode = WAL",
            "PRAGMA synchronous = FULL",
            "PRAGMA secure_delete = ON",
            "CREATE TABLE IF NOT EXISTS KeyValueStore (key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL)",
        )
    }
}
