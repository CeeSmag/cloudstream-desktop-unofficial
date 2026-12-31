package sidecar.plugindata

import com.fasterxml.jackson.databind.JsonNode
import sidecar.replyMapper
import java.io.File
import java.util.zip.ZipFile

/** The names a plugin's data is filed under: that of its file, and the one it has in the runtime. */
internal data class PluginNames(val file: String, val internal: String) {
    /** What the settings start with that only this plugin has, whichever file it opens for them. */
    val ownPrefix: String get() = internal + "_"

    companion object {
        private const val MANIFEST = "manifest.json"
        private const val MAX_MANIFEST_BYTES = 1024 * 1024

        /** Reads the names out of the installed file [plugin], in the order `ExtensionLoader` does. */
        fun of(plugin: File): PluginNames {
            val manifest = runCatching { manifestOf(plugin) }.getOrNull()
            fun text(field: String) = manifest?.get(field)?.takeIf { it.isTextual }?.asText()
            val file = plugin.nameWithoutExtension
            return PluginNames(
                file,
                text("internalName") ?: text("name") ?: text("pluginClassName")?.substringAfterLast('.') ?: file,
            )
        }

        private fun manifestOf(plugin: File): JsonNode? = ZipFile(plugin).use { zip ->
            val entry = zip.getEntry(MANIFEST) ?: return null
            replyMapper.readTree(zip.getInputStream(entry).use { it.readNBytes(MAX_MANIFEST_BYTES) })
        }
    }
}
