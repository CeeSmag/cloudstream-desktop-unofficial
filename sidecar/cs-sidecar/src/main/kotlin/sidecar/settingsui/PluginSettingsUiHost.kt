package sidecar.settingsui

import com.fasterxml.jackson.databind.JsonNode
import com.lagradost.cloudstream3.plugins.Plugin
import com.lagradost.runtime.loader.ExtensionLoader
import sidecar.ExtensionPathJail
import java.io.File

/**
 * JSON-RPC entry point for `open_plugin_settings_ui`, `input_plugin_settings_ui`,
 * `poll_plugin_settings_ui`, and `close_plugin_settings_ui`.
 */
class PluginSettingsUiHost(
    private val session: PluginSettingsUiSession = PluginSettingsUiSession(),
) {
    fun open(params: JsonNode): SettingsUiUpdate {
        val path = params["path"].asText()
        val file = ExtensionPathJail.requireInsideExtensions(path)
        val plugin = findLoadedPlugin(file)
            ?: error("plugin is not loaded: ${file.name}")
        val internalName = ExtensionLoader.classLoaders[plugin.javaClass.classLoader]
            ?: file.nameWithoutExtension
        val width = params["width"]?.asInt() ?: 520
        val height = params["height"]?.asInt() ?: 740
        val scale = params["scale"]?.asDouble()?.toFloat() ?: 1.0f
        val showsPages = params["showsPages"]?.asBoolean() ?: false
        return session.open(plugin, internalName, width, height, scale, showsPages)
    }

    fun input(params: JsonNode): SettingsUiUpdate {
        val sessionId = params["sessionId"].asText()
        val input = SettingsUiInput(
            kind = params["kind"].asText(),
            x = params["x"]?.asDouble()?.toFloat() ?: 0f,
            y = params["y"]?.asDouble()?.toFloat() ?: 0f,
            deltaX = params["deltaX"]?.asDouble()?.toFloat() ?: 0f,
            deltaY = params["deltaY"]?.asDouble()?.toFloat() ?: 0f,
            key = params["key"]?.takeUnless { it.isNull }?.asText().orEmpty(),
            text = params["text"]?.takeUnless { it.isNull }?.asText().orEmpty(),
            ctrl = params["ctrl"]?.asBoolean() ?: false,
            shift = params["shift"]?.asBoolean() ?: false,
            alt = params["alt"]?.asBoolean() ?: false,
            meta = params["meta"]?.asBoolean() ?: false,
            width = params["width"]?.asInt() ?: 0,
            height = params["height"]?.asInt() ?: 0,
            scale = params["scale"]?.asDouble()?.toFloat() ?: 1.0f,
            events = params["events"],
        )
        return session.input(sessionId, input)
    }

    fun poll(params: JsonNode): SettingsUiUpdate =
        session.poll(params["sessionId"].asText())

    fun close(params: JsonNode): SettingsUiUpdate =
        session.close(params["sessionId"]?.takeUnless { it.isNull }?.asText())

    fun shutdown() = session.shutdown()

    private fun findLoadedPlugin(file: File): Plugin? =
        (ExtensionLoader.plugins[file.absolutePath] ?: ExtensionLoader.plugins[file.path]) as? Plugin
}
