package sidecar.plugindata

import com.lagradost.common.storage.PluginSettingsSchemaRegistry
import sidecar.PluginSettings
import sidecar.PluginSettingsScan
import sidecar.SidecarLog
import sidecar.classesIn
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/**
 * Notes which settings files each plugin opened, in `<data folder>/opened_settings/<plugin file>.txt`: the
 * stored settings themselves do not say whose they are, and they move with a plugin when it is trusted.
 */
internal class OpenedSettings(private val root: File) {
    private fun note(plugin: String) = File(File(root, FOLDER), "$plugin.txt")

    /** The files the plugin opened since this is noted, or null when it has not run since. */
    fun of(plugin: String): Set<String>? =
        note(plugin).takeIf { it.isFile }?.readLines()?.filter { it.isNotEmpty() }?.toSet()

    fun add(plugin: String, prefixes: Set<String>) {
        val before = of(plugin).orEmpty()
        val now = before + prefixes.filterNot { it.any(Char::isISOControl) }
        if (now == before) return
        val target = note(plugin).toPath()
        Files.createDirectories(target.parent)
        // `Files.createTempFile`: `File.createTempFile` fails in the plugins' sandbox (see `PluginJarStamp`).
        val part = Files.createTempFile(target.parent, plugin, ".part")
        try {
            Files.write(part, now.sorted())
            Files.move(part, target, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
        } finally {
            Files.deleteIfExists(part)
        }
    }

    fun forget(plugin: String) {
        Files.deleteIfExists(note(plugin).toPath())
    }

    /**
     * Every settings file [plugin] is known to open: noted while it ran, or named in its code. Its code alone
     * does not name them all (some names are put together at run time), and the notes begin with this version.
     */
    fun known(plugin: PluginNames): OpenedFiles =
        OpenedFiles(plugin, of(plugin.file).orEmpty() + inCode(plugin))

    /** What the others open. Their code is only looked through as long as they have no note. */
    fun ofOthers(plugin: PluginNames, extensions: File): List<OpenedFiles> =
        extensions.listFiles { file -> file.extension == "cs3" }.orEmpty()
            .filter { it.nameWithoutExtension != plugin.file }
            .map(PluginNames::of)
            .map { other -> OpenedFiles(other, of(other.file) ?: inCode(other)) }

    private fun inCode(plugin: PluginNames): Set<String> = try {
        val jar = CONVERTED.map { File(root, "cache/plugins/${plugin.file}$it") }.firstOrNull { it.isFile }
        if (jar == null) emptySet() else PluginSettings.codePrefixes(plugin.internal, PluginSettingsScan.scan(classesIn(jar).asSequence()))
    } catch (unreadable: IOException) {
        SidecarLog.warn("the converted code of ${plugin.file} could not be looked through: ${unreadable.message}")
        emptySet()
    }

    private companion object {
        const val FOLDER = "opened_settings"
        val CONVERTED = listOf("-jvm.jar", "-secure.jar")
    }
}

/**
 * Keeps the note of the plugin this process runs up to date. The runtime registers every settings file when
 * it is opened; this looks after each of the app's calls whether there are new ones.
 */
internal class OpenedSettingsWatch(
    private val notes: OpenedSettings?,
    private val opened: () -> Set<String> = { PluginSettingsSchemaRegistry.schemas.keys.toSet() },
) {
    private var plugin: String? = null
    private var noted = 0

    /** The process now runs the plugin of this file. */
    @Synchronized
    fun runs(path: String) {
        plugin = File(path).nameWithoutExtension
        noted = 0
    }

    /** Never fails the call it comes after: the next one tries again. */
    @Synchronized
    fun look() {
        val plugin = plugin ?: return
        val now = opened()
        if (now.size == noted) return
        try {
            notes?.add(plugin, now)
            noted = now.size
        } catch (failure: IOException) {
            SidecarLog.warn("which settings $plugin opened could not be noted: ${failure.message}")
        }
    }
}
