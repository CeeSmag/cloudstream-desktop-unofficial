package sidecar

import com.fasterxml.jackson.databind.JsonNode
import com.lagradost.runtime.loader.ExtensionLoader
import java.io.File
import java.util.zip.ZipFile

/** Largest class file read while listing a plugin's settings. */
private const val MAX_CLASS_BYTES = 4L * 1024 * 1024

/** The `plugin_settings` / `save_plugin_settings` methods: finds the loaded plugin of a path. */
class PluginSettingsHost(private val settings: PluginSettings = PluginSettings(SidecarPrefStore, RegistryKeys)) {
    fun list(path: String): List<PluginSetting> = settings.list(codeOf(path))

    fun save(path: String, changes: JsonNode?) {
        val parsed = changes?.map { change ->
            PluginSettingChange(
                file = change["file"].asText(),
                key = change["key"].asText(),
                value = change["value"]?.takeUnless { it.isNull }?.asText(),
            )
        }.orEmpty()
        settings.save(codeOf(path), parsed)
    }

    private fun codeOf(path: String): PluginCode {
        val file = ExtensionPathJail.requireInsideExtensions(path)
        val plugin = ExtensionLoader.plugins[file.absolutePath] ?: ExtensionLoader.plugins[file.path]
            ?: error("plugin is not loaded: ${file.name}")
        val loader = plugin.javaClass.classLoader
        val internalName = ExtensionLoader.classLoaders[loader] ?: file.nameWithoutExtension
        // The class loader reads the converted jar; `classLoaderToJar` holds the original `.cs3` (DEX).
        val jar = convertedJarOf(loader) ?: error("no converted jar for ${file.name}")
        return PluginCode(internalName) { classesIn(jar).asSequence() }
    }

    private fun convertedJarOf(loader: ClassLoader?): File? =
        (loader as? java.net.URLClassLoader)?.urLs
            ?.firstOrNull { it.protocol == "file" && it.path.endsWith(".jar") }
            ?.let { File(it.toURI()) }

    /** Every class of a plugin jar, read at once (the jar is closed again before scanning). */
    private fun classesIn(jar: File): List<ByteArray> = ZipFile(jar).use { zip ->
        zip.entries().asSequence()
            .filter { it.name.endsWith(".class") && !it.isDirectory && it.size in 0..MAX_CLASS_BYTES }
            .map { entry -> zip.getInputStream(entry).use { it.readBytes() } }
            .toList()
    }
}
