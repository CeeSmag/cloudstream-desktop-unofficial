/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/plugins/PluginManager.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Exposes official constants, PluginData (+ toSitePlugin), metadata maps (plugins, urlPlugins
 *   backed by ConcurrentHashMap), filename helpers, and safe in-memory unloadPlugin.
 * - Security: NEVER loads plugins via PathClassLoader, NEVER downloads .cs3 files from inside a
 *   plugin, and NEVER deletes files or directories (deleteRepositoryData, deleteAllOatFiles, and
 *   downloadPlugin are disabled no-ops/false). The Rust host + ExtensionLoader own plugin lifecycle.
 */
package com.lagradost.cloudstream3.plugins

import android.app.Activity
import android.content.Context
import com.fasterxml.jackson.annotation.JsonProperty
import com.lagradost.cloudstream3.APIHolder
import com.lagradost.cloudstream3.APIHolder.removePluginMapping
import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKey
import com.lagradost.cloudstream3.PROVIDER_STATUS_OK
import com.lagradost.cloudstream3.actions.VideoClickActionHolder
import com.lagradost.cloudstream3.plugins.RepositoryManager.ONLINE_PLUGINS_FOLDER
import com.lagradost.cloudstream3.utils.extractorApis
import com.lagradost.runtime.loader.stubs.FileAccessStub
import kotlinx.coroutines.sync.Mutex
import sidecar.SidecarLog
import java.io.File
import java.util.concurrent.ConcurrentHashMap

const val PLUGINS_KEY = "PLUGINS_KEY"
const val PLUGINS_KEY_LOCAL = "PLUGINS_KEY_LOCAL"

const val EXTENSIONS_CHANNEL_ID = "cloudstream3.extensions"
const val EXTENSIONS_CHANNEL_NAME = "Extensions"
const val EXTENSIONS_CHANNEL_DESCRIPT = "Extension notification channel"

data class PluginData(
    @JsonProperty("internalName") val internalName: String,
    @JsonProperty("url") val url: String?,
    @JsonProperty("isOnline") val isOnline: Boolean,
    @JsonProperty("filePath") val filePath: String,
    @JsonProperty("version") val version: Int,
) {
    fun toSitePlugin(): SitePlugin {
        val file = File(this.filePath)
        // The path is whatever the plugin wrote into it, so this asks as the plugin itself would.
        val size = FileAccessStub.length(file)
        return SitePlugin(
            url = this.filePath,
            status = PROVIDER_STATUS_OK,
            version = maxOf(1, version),
            apiVersion = 1,
            name = internalName,
            internalName = internalName,
            authors = emptyList(),
            description = file.name,
            repositoryUrl = null,
            tvTypes = null,
            language = null,
            iconUrl = null,
            fileSize = size,
            fileHash = null,
        )
    }

    companion object {
    }
}

const val PLUGIN_VERSION_NOT_SET = Int.MIN_VALUE
const val PLUGIN_VERSION_ALWAYS_UPDATE = -1

object PluginManager {

    val lock = Mutex()
    const val TAG = "PluginManager"

    @Volatile
    var currentlyLoading: String? = null

    /** Maps filepath to loaded plugin instance (thread-safe). */
    val plugins: MutableMap<String, BasePlugin> = ConcurrentHashMap()

    /** Maps url to loaded plugin instance (thread-safe). */
    val urlPlugins: MutableMap<String, BasePlugin> = ConcurrentHashMap()

    @Volatile
    var loadedLocalPlugins: Boolean = false
        private set

    @Volatile
    var loadedOnlinePlugins: Boolean = false
        private set

    fun getPluginsOnline(): Array<PluginData> =
        getKey<Array<PluginData>>(PLUGINS_KEY) ?: emptyArray()

    fun getPluginsLocal(): Array<PluginData> =
        getKey<Array<PluginData>>(PLUGINS_KEY_LOCAL) ?: emptyArray()

    fun isSafeMode(): Boolean = false

    fun checkSafeModeFile(): Boolean = false

    /** Safe no-op on desktop: plugins cannot delete host repositories. */
    suspend fun deleteRepositoryData(repositoryPath: String) {
        SidecarLog.warn("PluginManager.deleteRepositoryData is disabled on desktop sidecar")
    }

    /** Safe no-op on desktop: JVM sidecar has no Android oat directory. */
    fun deleteAllOatFiles(context: Context) {
        // No-op on desktop JVM.
    }

    /** Unregisters in-memory provider/extractor/action entries for [absolutePath] without touching disk. */
    fun unloadPlugin(absolutePath: String) {
        val plugin = plugins.remove(absolutePath) ?: return
        runCatching { plugin.beforeUnload() }

        APIHolder.apis.filter { api -> api.sourcePlugin == plugin.filename }.forEach {
            removePluginMapping(it)
        }
        APIHolder.allProviders.withLock {
            APIHolder.allProviders.removeAll { provider -> provider.sourcePlugin == plugin.filename }
        }
        extractorApis.withLock {
            extractorApis.removeAll { extractor -> extractor.sourcePlugin == plugin.filename }
        }
        VideoClickActionHolder.allVideoClickActions.withLock {
            VideoClickActionHolder.allVideoClickActions.removeAll { action -> action.sourcePlugin == plugin.filename }
        }
        urlPlugins.entries.removeIf { (_, value) -> value == plugin }
    }

    fun getPluginSanitizedFileName(name: String): String {
        val cleaned = name.replace(Regex("[^a-zA-Z0-9._-]"), "_")
        return "$cleaned.${name.hashCode()}"
    }

    fun getPluginPath(
        context: Context,
        internalName: String,
        repositoryUrl: String,
    ): File {
        val folderName = getPluginSanitizedFileName(repositoryUrl)
        val fileName = getPluginSanitizedFileName(internalName)
        return File("${context.filesDir}/$ONLINE_PLUGINS_FOLDER/$folderName/$fileName.cs3")
    }

    /** Disabled on desktop: plugins cannot download/install other plugins directly. */
    suspend fun downloadPlugin(
        activity: Activity,
        pluginUrl: String,
        pluginHash: String?,
        internalName: String,
        repositoryUrl: String,
        loadPlugin: Boolean,
    ): Boolean {
        SidecarLog.warn("PluginManager.downloadPlugin is disabled on desktop sidecar")
        return false
    }

    /** Disabled on desktop: plugins cannot download/install other plugins directly. */
    suspend fun downloadPlugin(
        activity: Activity,
        pluginUrl: String,
        pluginHash: String?,
        internalName: String,
        file: File,
        loadPlugin: Boolean,
    ): Boolean {
        SidecarLog.warn("PluginManager.downloadPlugin is disabled on desktop sidecar")
        return false
    }

    /** Disabled on desktop: plugins cannot delete other plugin files. */
    suspend fun deletePlugin(file: File): Boolean {
        SidecarLog.warn("PluginManager.deletePlugin is disabled on desktop sidecar")
        return false
    }
}
