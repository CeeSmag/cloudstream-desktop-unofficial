package sidecar.plugindata

import sidecar.PluginSettings

/** Whose a stored setting is, as seen from one plugin. */
internal enum class Owner {
    /** Only this plugin opens the settings file it is in. */
    THIS,

    /** Another plugin opens that file too. */
    SHARED,

    /** Another plugin's. */
    ANOTHER,

    /** In a file no plugin is known to open. */
    UNKNOWN,
}

/** A plugin and the settings files it is known to open, each as the beginning of its keys (`SampleCine_`). */
internal data class OpenedFiles(val plugin: PluginNames, val prefixes: Set<String>)

/**
 * Tells whose a stored setting is. All plugins of a data folder keep theirs in one table, under keys that
 * begin with the name of the settings file; which plugin opened it is not in there.
 */
internal class SettingOwners(private val mine: OpenedFiles, others: List<OpenedFiles>) {
    private val theirNames = others.map { it.plugin.ownPrefix }.toSet() - mine.plugin.ownPrefix
    private val theirs = others.flatMap { it.prefixes }.toSet() + theirNames

    /** Without the files of the app, which belong to nobody, and those that bear another plugin's name. */
    private val ownFiles = mine.prefixes.filterNot { it in theirNames || isAppFile(it) }.toSet() + mine.plugin.ownPrefix

    fun ownerOf(key: String): Owner {
        if (key in RUNTIME_KEYS) return Owner.ANOTHER
        // The longest beginning counts: `Sample_` must not claim what is in `Sample_Cine_`.
        val file = (ownFiles + theirs).filter(key::startsWith).maxByOrNull { it.length }
        return when {
            file == null -> Owner.UNKNOWN
            file !in ownFiles -> if (isAppFile(file)) Owner.UNKNOWN else Owner.ANOTHER
            file in theirs -> Owner.SHARED
            else -> Owner.THIS
        }
    }

    companion object {
        /** The runtime's own keys: which plugins skip the guards is never taken from one folder to the other. */
        private val RUNTIME_KEYS = setOf("trusted_plugins_set")

        /** `DesktopSharedPreferences` puts a plugin's name in the place of these when it knows the plugin. */
        private fun isAppFile(prefix: String) =
            PluginSettings.prefixOf(prefix.removeSuffix("_"), "") == "_"
    }
}
