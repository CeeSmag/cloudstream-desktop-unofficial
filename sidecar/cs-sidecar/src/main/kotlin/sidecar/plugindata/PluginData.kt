package sidecar.plugindata

import sidecar.SidecarLog
import java.io.File
import java.util.Base64

/** A part of what a plugin has stored, on its way from one data folder to the other. */
internal data class DataPage(
    /** The settings files the plugin opened. */
    val opened: Set<String>,
    val settings: List<StoredSetting>,
    val files: List<FilePart>,
    /** Nothing follows. */
    val done: Boolean,
)

/** How much one page holds; tests make it small. */
internal data class PageLimits(val characters: Int = 2 * 1024 * 1024, val fileBytes: Int = 1024 * 1024)

/**
 * What one plugin has stored in the data folder [root]: its settings, which stand in one table with those of
 * all others there, and its files.
 *
 * Only data ever leaves a data folder. Converted plugins, native libraries and the notes that vouch for them
 * are made anew on the other side, because the one an untrusted plugin can write to may hold anything.
 */
internal class PluginData(private val root: File, private val plugin: PluginNames, extensions: File) {
    private val notes = OpenedSettings(root)
    private val table = SettingsTable(File(root, "data/cloudstream.db"))
    private val files = PluginFiles(root, plugin)
    private val opened by lazy { notes.known(plugin) }
    private val owners by lazy { SettingOwners(opened, notes.ofOthers(plugin, extensions)) }

    /**
     * What goes along, page by page. [withUnknown] also takes the settings nobody is known to own: right on
     * the way to the trusted side, whose plugins may read everything anyway; wrong on the way back, because
     * they may be the login of another trusted plugin.
     */
    fun pages(withUnknown: Boolean, limits: PageLimits = PageLimits()): Iterator<DataPage> = iterator {
        val settings = table.read().mapNotNull { (key, value) -> toTake(key, value, withUnknown) }
        val stored = files.stored()
        SidecarLog.info("${plugin.file}: ${settings.size} settings and ${stored.size} files go along")
        for (some in inPages(settings, limits)) yield(page(settings = some))
        for (file in stored) {
            var offset = 0L
            do {
                val bytes = file.file.readPiece(offset, limits.fileBytes)
                val isLast = bytes.size < limits.fileBytes
                val part = FilePart(file.path, offset, Base64.getEncoder().encodeToString(bytes), isLast)
                yield(page(files = listOf(part)))
                offset += bytes.size
            } while (!isLast)
        }
        yield(page(done = true))
    }

    /**
     * Takes in the pages of the other data folder. The settings are written with the last one, all or none.
     *
     * The pages may come from where any untrusted plugin can write, so nothing in them is believed: whose a
     * setting is is judged again here, and no other plugin of this folder gets anything changed.
     */
    fun importer(): (DataPage) -> Unit {
        val settings = mutableListOf<StoredSetting>()
        return { page ->
            // First, so that what follows can be told apart again should it be left half done.
            notes.add(plugin.file, page.opened)
            settings += page.settings
            page.files.forEach { files.write(it, Base64.getDecoder().decode(it.base64)) }
            if (page.done) {
                val taken = settings.associateWith { owners.ownerOf(it.key) }.filterValues { it != Owner.ANOTHER }
                table.write(taken.keys) { !it.onlyIfMissing && taken[it] == Owner.THIS }
            }
        }
    }

    /** Deletes what went along and nobody else here uses. */
    fun delete() {
        val keys = table.read().filter { (key, value) -> isMovable(value) && owners.ownerOf(key) == Owner.THIS }.keys
        table.delete(keys)
        files.delete()
        notes.forget(plugin.file)
        SidecarLog.info("${plugin.file}: ${keys.size} settings and its files deleted here, they live on the other side now")
    }

    private fun toTake(key: String, value: String, withUnknown: Boolean): StoredSetting? {
        val owner = owners.ownerOf(key)
        if (owner == Owner.ANOTHER || owner == Owner.UNKNOWN && !withUnknown) return null
        if (!isMovable(value)) {
            SidecarLog.warn("a setting of ${value.length} characters is too large to go along")
            return null
        }
        return StoredSetting(key, value, onlyIfMissing = owner != Owner.THIS)
    }

    private fun page(settings: List<StoredSetting> = emptyList(), files: List<FilePart> = emptyList(), done: Boolean = false) =
        DataPage(opened.prefixes, settings, files, done)

    private fun inPages(settings: List<StoredSetting>, limits: PageLimits): List<List<StoredSetting>> {
        val pages = mutableListOf<MutableList<StoredSetting>>()
        var room = 0
        for (setting in settings) {
            val size = setting.key.length + setting.value.length
            if (pages.isEmpty() || size > room) {
                pages += mutableListOf<StoredSetting>()
                room = limits.characters
            }
            pages.last() += setting
            room -= size
        }
        return pages
    }

    private companion object {
        /** A page must fit into one line of the app's protocol (32 MiB), with everything in it escaped. */
        const val MAX_VALUE = 4 * 1024 * 1024

        fun isMovable(value: String) = value.length <= MAX_VALUE
    }
}
