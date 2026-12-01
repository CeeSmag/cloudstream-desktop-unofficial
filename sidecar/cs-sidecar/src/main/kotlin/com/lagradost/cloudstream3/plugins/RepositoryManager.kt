/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/plugins/RepositoryManager.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Preserves AddedRepositories handoff to the Rust host app (take_added_repositories) when
 *   aggregator plugins call addRepository(...).
 * - Read-only manifest/plugin-list queries (parseRepoUrl, parseRepository, getRepoPlugins)
 *   route through the guarded shared `app` client.
 * - Security: downloadPluginToFile always returns null and removeRepository is a safe no-op;
 *   the desktop host app owns all plugin file downloads and deletions.
 */
package com.lagradost.cloudstream3.plugins

import android.content.Context
import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKey
import com.lagradost.cloudstream3.amap
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.mvvm.logError
import com.lagradost.cloudstream3.mvvm.safeAsync
import com.lagradost.cloudstream3.ui.settings.extensions.RepositoryData
import sidecar.AddedRepositories
import sidecar.SidecarLog
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

object RepositoryManager {
    @JvmField
    val `$stable`: Int = 0

    const val ONLINE_PLUGINS_FOLDER = "Extensions"

    val PREBUILT_REPOSITORIES: Array<RepositoryData> by lazy {
        getKey<Array<RepositoryData>>("PREBUILT_REPOSITORIES") ?: emptyArray()
    }

    private val GH_REGEX =
        Regex("^https://raw\\.githubusercontent\\.com/([A-Za-z0-9-]+)/([A-Za-z0-9_.-]+)/(.*)$")

    /** Returns a SHA-256 string (`sha256-<hex>`) of [file]. */
    fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { fis ->
            val buffer = ByteArray(8192)
            var read = fis.read(buffer)
            while (read != -1) {
                digest.update(buffer, 0, read)
                read = fis.read(buffer)
            }
        }
        return "sha256-" + digest.digest().joinToString("") { "%02x".format(it) }
    }

    fun convertRawGitUrl(url: String): String {
        if (getKey<Boolean>("jsdelivr_proxy_key") != true) return url
        val match = GH_REGEX.find(url) ?: return url
        val (user, repo, rest) = match.destructured
        return "https://cdn.jsdelivr.net/gh/$user/$repo@$rest"
    }

    suspend fun parseRepoUrl(url: String): String? {
        val fixedUrl = url.trim()
        val csRepoPrefix = Regex("^(cloudstreamrepo://)|(https://cs\\.repo/\\??)")
        return if (fixedUrl.contains(csRepoPrefix)) {
            fixedUrl.replace(csRepoPrefix, "").let {
                if (!it.contains("^https?://".toRegex())) "https://$it" else it
            }
        } else if (fixedUrl.contains("^https?://".toRegex())) {
            fixedUrl
        } else if (fixedUrl.matches("^[a-zA-Z0-9!_-]+$".toRegex())) {
            safeAsync {
                if (fixedUrl.startsWith("!")) {
                    val response = app.get("https://py.md/${fixedUrl.removePrefix("!")}", allowRedirects = false)
                    val target = response.headers["Location"] ?: return@safeAsync null
                    if (target.startsWith("https://py.md/404")) return@safeAsync null
                    if (target.removeSuffix("/") == "https://py.md") return@safeAsync null
                    target
                } else {
                    val response = app.get("https://cutt.ly/$fixedUrl", allowRedirects = false)
                    val target = response.headers["Location"] ?: return@safeAsync null
                    if (target.startsWith("https://cutt.ly/404")) return@safeAsync null
                    if (target.removeSuffix("/") == "https://cutt.ly") return@safeAsync null
                    target
                }
            }
        } else {
            null
        }
    }

    /** Downloads and parses a repository manifest; `null` when it cannot be read. */
    suspend fun parseRepository(url: String): Repository? {
        return try {
            val resolved = parseRepoUrl(url) ?: url
            val repository = app.get(
                convertRawGitUrl(resolved),
                cacheTime = 15,
                cacheUnit = TimeUnit.MINUTES,
            ).parsedSafe<Repository>()
            if (repository == null) SidecarLog.warn("repository manifest not readable: $url")
            repository
        } catch (failure: Throwable) {
            SidecarLog.warn("cannot read repository $url: $failure")
            null
        }
    }

    private suspend fun parsePlugins(pluginUrl: String): List<SitePlugin> {
        return try {
            app.get(
                convertRawGitUrl(pluginUrl),
                cacheTime = 15,
                cacheUnit = TimeUnit.MINUTES,
            ).parsed<Array<SitePlugin>>().toList()
        } catch (t: Throwable) {
            logError(t)
            emptyList()
        }
    }

    suspend fun getRepoPlugins(repositoryData: RepositoryData): List<PluginWrapper>? {
        val repo = parseRepository(repositoryData.url) ?: return null
        return repo.pluginLists.amap { url ->
            parsePlugins(url).map { PluginWrapper(repo, repositoryData, it) }
        }.flatten()
    }

    /**
     * Blocked on desktop: plugins must not download `.cs3` executables directly onto disk.
     * The Rust host app owns all extension installation and verification.
     */
    suspend fun downloadPluginToFile(
        context: Context,
        pluginUrl: String,
        file: File,
        expectedFileHash: String?,
    ): File? {
        SidecarLog.warn("RepositoryManager.downloadPluginToFile is disabled on desktop sidecar")
        return null
    }

    /** Queues a repository for the host app (`take_added_repositories`). */
    suspend fun addRepository(repository: RepositoryData) {
        val name = repository.name.ifBlank { repository.url }
        AddedRepositories.add(
            RepositoryData(
                iconUrl = repository.iconUrl?.trim()?.ifEmpty { null },
                name = name,
                url = repository.url,
                description = repository.description,
            ),
        )
    }

    /** Repositories plugins added during this run; the host app keeps the authoritative list. */
    fun getRepositories(): Array<RepositoryData> =
        AddedRepositories.known().map { RepositoryData(null, it, it) }.toTypedArray()

    /** Safe no-op on desktop: plugins cannot delete host repositories or directories. */
    suspend fun removeRepository(context: Context, repository: RepositoryData) {
        SidecarLog.warn("RepositoryManager.removeRepository is disabled on desktop sidecar")
    }
}
