/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/plugins/RepositoryManager.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Removed kotlinx.serialization annotations (Jackson @JsonProperty preserved).
 * - Added Compose $stable companion fields for plugins compiled with Compose stability checks.
 */
package com.lagradost.cloudstream3.plugins

import com.fasterxml.jackson.annotation.JsonProperty
import com.lagradost.cloudstream3.ui.settings.extensions.RepositoryData

/** The manifest (`repo.json`) of an extension repository; matches official CloudStream shape. */
data class Repository(
    @JsonProperty("iconUrl") val iconUrl: String?,
    @JsonProperty("name") val name: String,
    @JsonProperty("description") val description: String?,
    @JsonProperty("manifestVersion") val manifestVersion: Int,
    @JsonProperty("pluginLists") val pluginLists: List<String>,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

/**
 * Status int as the following:
 * 0: Down
 * 1: Ok
 * 2: Slow
 * 3: Beta only
 */
data class SitePlugin(
    @JsonProperty("url") val url: String,
    @JsonProperty("status") val status: Int,
    @JsonProperty("version") val version: Int,
    @JsonProperty("apiVersion") val apiVersion: Int,
    @JsonProperty("name") val name: String,
    @JsonProperty("internalName") val internalName: String,
    @JsonProperty("authors") val authors: List<String>,
    @JsonProperty("description") val description: String?,
    @JsonProperty("repositoryUrl") val repositoryUrl: String?,
    @JsonProperty("tvTypes") val tvTypes: List<String>?,
    @JsonProperty("language") val language: String?,
    @JsonProperty("iconUrl") val iconUrl: String?,
    @JsonProperty("fileSize") val fileSize: Long?,
    @JsonProperty("fileHash") val fileHash: String?,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

data class PluginWrapper(
    @JsonProperty("repository") val repository: Repository,
    @JsonProperty("repositoryData") val repositoryData: RepositoryData,
    @JsonProperty("plugin") val plugin: SitePlugin,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0

        private val localRepository = Repository("", "", "", 1, emptyList())
        private val localRepositoryData = RepositoryData("", "", "")

        fun getLocalPluginWrapper(plugin: SitePlugin): PluginWrapper =
            PluginWrapper(localRepository, localRepositoryData, plugin)
    }
}
