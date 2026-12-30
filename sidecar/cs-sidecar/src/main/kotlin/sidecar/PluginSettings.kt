package sidecar

import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import com.lagradost.common.db.DatabaseFactory
import com.lagradost.common.storage.DesktopDataStore
import com.lagradost.common.storage.PluginSettingsSchemaRegistry

/** One preference of a plugin, as the app's settings form sees it. */
data class PluginSetting(
    /** The stored prefix (`HomeMedia_`): the value lives under `file + key`. */
    val file: String,
    val key: String,
    /** `text`, `bool`, `int`, `long`, `float` or `text_set`. */
    val kind: String,
    /** The stored value, or null while the plugin's default applies. */
    val value: JsonNode?,
    val default: JsonNode?,
    /** The plugin read it while running (not only found in its code). */
    val seen: Boolean,
)

/** One value the viewer set; a null [value] removes it so the plugin's default applies again. */
data class PluginSettingChange(val file: String, val key: String, val value: String?)

/** Where preference values are kept (the sidecar's `KeyValueStore`; a map in tests). */
interface PrefStore {
    fun read(storageKey: String): String?
    fun write(storageKey: String, json: String)
    fun remove(storageKey: String)

    /** Gets every stored value into memory, where they are otherwise only once somebody asked for them. */
    fun loadAll() = Unit
}

/** Reads registered keys (`PluginSettingsSchemaRegistry`); a stand-in in tests. */
fun interface ReadKeys {
    /** `key -> (type, default)` of the keys read under [prefix] so far. */
    fun under(prefix: String): Map<String, Pair<String, Any?>>
}

/** The plugin being configured: its internal name and its classes. */
class PluginCode(val internalName: String, val classes: () -> Sequence<ByteArray>)

/**
 * Lists and saves the preferences of one plugin (see docs/PLUGIN_SETTINGS.md). Only keys of that
 * plugin are listed, and only listed keys can be saved.
 */
class PluginSettings(private val store: PrefStore, private val readKeys: ReadKeys) {
    private val mapper: ObjectMapper = jacksonObjectMapper()

    fun list(plugin: PluginCode): List<PluginSetting> {
        val scan = PluginSettingsScan.scan(plugin.classes())
        val opened = codePrefixes(plugin.internalName, scan)
        val found = linkedMapOf<Pair<String, String>, PluginSetting>()
        for (key in scan.keys) {
            val prefix = prefixFor(key.source, plugin.internalName, opened) ?: continue
            found.putIfAbsent(prefix to key.key, setting(prefix, key.key, key.kind, key.default, seen = false))
        }
        for (prefix in opened + (plugin.internalName + "_")) {
            for ((key, typed) in readKeys.under(prefix)) {
                val kind = KIND_OF_TYPE[typed.first] ?: continue
                found[prefix to key] = setting(prefix, key, kind, typed.second ?: found[prefix to key]?.default, seen = true)
            }
        }
        return found.values.toList()
    }

    /** Writes [changes]; refuses all of them when one is not a listed key or not of its kind. */
    fun save(plugin: PluginCode, changes: List<PluginSettingChange>) {
        val listed = list(plugin).associateBy { it.file to it.key }
        val writes = changes.map { change ->
            val setting = listed[change.file to change.key]
                ?: throw IllegalArgumentException("${plugin.internalName} has no setting '${change.key}'")
            change to change.value?.let { encode(setting, it) }
        }
        for ((change, json) in writes) {
            val storageKey = change.file + change.key
            if (json == null) store.remove(storageKey) else store.write(storageKey, json)
        }
        SidecarLog.info("saved ${writes.size} setting(s) of ${plugin.internalName}: ${changes.map { it.key }}")
    }

    private fun setting(prefix: String, key: String, kind: String, default: Any?, seen: Boolean): PluginSetting {
        val stored = store.read(prefix + key)?.let { raw ->
            runCatching { mapper.readTree(raw) }
                .onFailure { failure ->
                    SidecarLog.warn(
                        "plugin setting '$key' (prefix=$prefix) has unreadable stored JSON: ${failure.message ?: failure::class.simpleName}",
                    )
                }
                .getOrNull()
        }
        val defaultNode = default?.let { mapper.valueToTree<JsonNode>(it) }
        return PluginSetting(prefix, key, kind, stored, defaultNode, seen)
    }

    private fun encode(setting: PluginSetting, text: String): String {
        val value: Any = when (setting.kind) {
            "text" -> text
            "bool" -> text.toBooleanStrictOrNull() ?: refuse(setting, text)
            "int" -> text.trim().toIntOrNull() ?: refuse(setting, text)
            "long" -> text.trim().toLongOrNull() ?: refuse(setting, text)
            "float" -> text.trim().toFloatOrNull() ?: refuse(setting, text)
            "text_set" -> text.lines().map { it.trim() }.filter { it.isNotEmpty() }.toSet()
            else -> refuse(setting, text)
        }
        return mapper.writeValueAsString(value)
    }

    private fun refuse(setting: PluginSetting, text: String): Nothing =
        throw IllegalArgumentException("'${setting.key}' takes ${setting.kind}, not '${text.take(40)}'")

    companion object {
        /** Files that libraries bundled into many plugins keep for themselves (not settings). */
        val LIBRARY_FILES = setOf("example-a_donation_prefs")

        private val KIND_OF_TYPE = mapOf(
            "String" to "text",
            "Boolean" to "bool",
            "Int" to "int",
            "Long" to "long",
            "Float" to "float",
            "StringSet" to "text_set",
        )

        /** The stored prefix of a file name, renamed like `DesktopSharedPreferences` does. */
        fun prefixOf(fileName: String, internalName: String): String {
            val prefName = fileName + "_"
            val renamed = prefName == "com.lagradost.cloudstream3_" || prefName == "rebuild_preference_" ||
                prefName == "settings_" || prefName == "default_preferences_" ||
                prefName.startsWith("settings") || prefName.startsWith("com.lagradost.cloudstream3") ||
                prefName.endsWith("_preferences_")
            return if (renamed) internalName + "_" else prefName
        }

        /** Prefixes the plugin's code opens (its files, and its own name for the app's preferences). */
        fun codePrefixes(internalName: String, scan: PrefScan): Set<String> = buildSet {
            scan.files.filter { it !in LIBRARY_FILES }.forEach { add(prefixOf(it, internalName)) }
            if (scan.usesAppPrefs) add(internalName + "_")
        }

        /** Where a scanned key is stored; null when the code does not say and the plugin opens several files. */
        fun prefixFor(source: PrefSource?, internalName: String, opened: Set<String>): String? = when (source) {
            PrefSource.AppPrefs -> internalName + "_"
            is PrefSource.Named -> if (source.name in LIBRARY_FILES) null else prefixOf(source.name, internalName)
            null -> opened.singleOrNull()
        }
    }
}

/** The sidecar's real store: written at once, not on `DesktopDataStore`'s background coroutine,
 *  because the app may stop this worker right after a save (reload, parking). */
object SidecarPrefStore : PrefStore {
    override fun read(storageKey: String): String? =
        DesktopDataStore.rawKeyCache[storageKey]
            ?: DatabaseFactory.database.cloudstreamDBQueries.selectKeyValue(storageKey).executeAsOneOrNull()

    override fun write(storageKey: String, json: String) {
        DatabaseFactory.database.cloudstreamDBQueries.insertKeyValue(storageKey, json)
        DesktopDataStore.rawKeyCache[storageKey] = json
    }

    override fun remove(storageKey: String) {
        DatabaseFactory.database.cloudstreamDBQueries.deleteKeyValue(storageKey)
        DesktopDataStore.rawKeyCache.remove(storageKey)
    }

    /** What is in memory already stays: it can be newer, as plugins' changes are written in the background. */
    override fun loadAll() {
        if (DesktopDataStore.isPreCacheLoaded) return
        DatabaseFactory.database.cloudstreamDBQueries.selectAllKeyValues().executeAsList()
            .forEach { DesktopDataStore.rawKeyCache.putIfAbsent(it.key, it.value_) }
    }
}

/** Keys the plugin read while running, from the pinned runtime's registry. */
object RegistryKeys : ReadKeys {
    override fun under(prefix: String): Map<String, Pair<String, Any?>> =
        PluginSettingsSchemaRegistry.schemas[prefix].orEmpty().mapValues { (_, schema) ->
            schema.type to schema.defaultValue
        }
}
