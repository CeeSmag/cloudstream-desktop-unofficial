package sidecar

import com.fasterxml.jackson.databind.JsonNode
import com.lagradost.cloudstream3.APIHolder
import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.HomePageResponse
import com.lagradost.cloudstream3.LoadResponse
import com.lagradost.cloudstream3.MainPageRequest
import com.lagradost.cloudstream3.SearchResponse
import com.lagradost.cloudstream3.SubtitleFile
import com.lagradost.cloudstream3.metaproviders.SyncRedirector
import com.lagradost.cloudstream3.utils.ExtractorLink
import com.lagradost.runtime.library.LibraryGuards
import com.lagradost.runtime.loader.ExtensionLoader
import com.lagradost.runtime.loader.PluginConversions
import kotlinx.coroutines.runBlocking
import java.io.File
import java.util.concurrent.TimeUnit

data class SearchPage(val items: List<SearchResponse>, val hasNext: Boolean)

data class MainPageEntry(val name: String, val data: String, val horizontalImages: Boolean)

data class ProviderInfo(
    val name: String,
    val mainUrl: String,
    val lang: String,
    val types: List<String>,
    val hasMainPage: Boolean,
    val mainPage: List<MainPageEntry>,
    val hasSettings: Boolean = false,
    /** The site wants its home page rows one after the other, this many milliseconds apart. */
    val sequentialMainPage: Boolean = false,
    val sequentialMainPageDelay: Long = 0L,
)

data class PlayableLinks(
    val success: Boolean,
    val links: List<ExtractorLink>,
    val subtitles: List<SubtitleFile>,
)

/** The blocking `load_links` call stops once this many seconds have passed and a stream is known. */
private const val LINK_DEADLINE_SECONDS = 30L

/** How long the blocking `load_links` waits for news before it checks the clock again. */
private const val BLOCKING_POLL_MS = 1000L

/** Longest part of a request payload written to the log. */
private const val MAX_LOGGED_DATA = 200

/**
 * Thin, protocol-agnostic facade over the loaded CloudStream providers.
 *
 * [requireGuards] throws unless the guards inside the shared libraries are in place; asked before
 * every untrusted plugin. A heap of [grownHeapMiB] has grown by converting a plugin; loading one and
 * using it stays well below.
 */
class ProviderService(
    private val requireGuards: () -> Unit = LibraryGuards::requireInstalled,
    private val grownHeapMiB: Long = 96,
) {
    private val linkSearches = LinkSearches(findSource = { name -> findProvider(name).asLinkSource() })
    private val videoInterception = VideoInterception(
        findProvider = { name -> APIHolder.allProviders.firstOrNull { it.name == name } },
    )

    /** A plugin was loaded here, or tried to: this process is no longer as it started. */
    @Volatile
    private var hasLoaded = false

    /**
     * Converts the plugin if that is still to be done, and says whether the app had better start this
     * process afresh before it loads the plugin: converting a big one takes much memory, which a JVM
     * keeps. None of the plugin's code has run then, and a process that has loaded something never
     * asks for it, so nothing in it can be lost.
     */
    fun convertsAtACost(path: String, trusted: Boolean): Boolean {
        val file = ExtensionPathJail.requireInsideExtensions(path)
        if (!trusted) requireGuards()
        if (hasLoaded || PluginConversions.isDone(file)) return false
        ExtensionLoader.transpileOrVerify(file, forceBypassSecurity = trusted)
        val heapMiB = Runtime.getRuntime().totalMemory() shr 20
        SidecarLog.info("converted ${file.name}, heap $heapMiB MiB")
        return heapMiB >= grownHeapMiB
    }

    fun loadExtension(path: String, trusted: Boolean): List<ProviderInfo> {
        SidecarLog.debug { "loadExtension path=$path trusted=$trusted" }
        val file = ExtensionPathJail.requireInsideExtensions(path)
        if (!trusted) requireGuards()
        hasLoaded = true
        val before = APIHolder.allProviders.toSet()
        ExtensionLoader.loadAndInit(file, forceBypassSecurity = trusted)
        val added = APIHolder.allProviders.filter { it !in before }.map(::describe)
        // Reusing an already-loaded instance adds nothing; still return that plugin's providers
        // so a reinstall after a failed unload does not look empty to the app.
        val providers = if (added.isNotEmpty()) {
            added
        } else {
            providersOwnedBy(file).map(::describe)
        }
        SidecarLog.info("loaded ${file.name}: providers=${providers.map { it.name }}")
        return providers
    }

    /** Drops a loaded plugin so the same path can register providers again on the next load. */
    fun unloadExtension(path: String) {
        SidecarLog.info("unloadExtension path=$path")
        val file = ExtensionPathJail.requireInsideExtensions(path)
        val ownedNames = providersOwnedBy(file).map { it.name }.toSet()
        videoInterception.cleanupForProviders(ownedNames)
        ExtensionLoader.unloadPlugin(file.absolutePath)
    }

    private fun providersOwnedBy(file: File): List<MainAPI> {
        val keys = buildSet {
            add(file.absolutePath)
            try {
                add(file.canonicalPath)
            } catch (_: Throwable) {
            }
        }
        return APIHolder.allProviders.filter { provider ->
            val source = provider.sourcePlugin ?: return@filter false
            keys.any { key -> source.equals(key, ignoreCase = true) }
        }
    }

    /** Paginated search (pages start at 1), preferring the newer API and falling back to the legacy one. */
    fun search(providerName: String, query: String, page: Int): SearchPage = runBlocking {
        SidecarLog.debug { "search provider=$providerName query=\"$query\" page=$page" }
        val provider = findProvider(providerName)
        val found = try {
            val result = provider.search(query, page)
            SearchPage(result?.items.orEmpty(), result?.hasNext ?: false)
        } catch (_: NotImplementedError) {
            SidecarLog.debug { "search provider=$providerName has no paged search; using the legacy one" }
            SearchPage(provider.search(query).orEmpty(), false)
        }
        SidecarLog.debug { "search provider=$providerName found ${found.items.size} items, more=${found.hasNext}" }
        found
    }

    fun mainPage(providerName: String, page: Int, entry: MainPageEntry): HomePageResponse? = runBlocking {
        SidecarLog.debug { "mainPage provider=$providerName page=$page row=\"${entry.name}\"" }
        val provider = findProvider(providerName)
        if (!provider.hasMainPage) {
            SidecarLog.debug { "mainPage provider=$providerName hasMainPage=false; skipping getMainPage" }
            return@runBlocking null
        }
        val response = provider.getMainPage(page, MainPageRequest(entry.name, entry.data, entry.horizontalImages))
        SidecarLog.debug { "mainPage provider=$providerName row=\"${entry.name}\" rows=${response?.items?.size ?: 0}" }
        response
    }

    fun load(providerName: String, url: String): LoadResponse? = runBlocking {
        SidecarLog.debug { "load provider=$providerName url=$url" }
        val provider = findProvider(providerName)
        val resolvedUrl = resolveLoadUrl(provider, url)
        val response = provider.load(resolvedUrl)
        if (response == null) {
            SidecarLog.warn("load provider=$providerName url=${redactUrlForLog(resolvedUrl)} returned null")
        } else {
            SidecarLog.debug { "load provider=$providerName url=$resolvedUrl found=true" }
        }
        response
    }

    /**
     * Resolves MAL / AniList sync URLs into provider-native URLs before `provider.load`, matching
     * official CloudStream's `ResultViewModel2.load` (`SyncRedirector.redirect`).
     */
    private suspend fun resolveLoadUrl(provider: MainAPI, url: String): String {
        val redirected = runCatching { SyncRedirector.redirect(url, provider) }
            .onFailure { failure ->
                SidecarLog.warn(
                    "SyncRedirector failed for provider=${provider.name} url=${redactUrlForLog(url)}: ${failure.message ?: failure::class.simpleName}",
                )
            }
            .getOrNull()
            ?.takeIf { it.isNotBlank() }
            ?: url
        if (redirected != url) {
            SidecarLog.debug {
                "SyncRedirector redirected provider=${provider.name} from=${redactUrlForLog(url)} to=${redactUrlForLog(redirected)}"
            }
        }
        return redirected
    }

    /**
     * The blocking way to get the streams of a title: waits for the whole search. Providers query
     * many hosts and some never answer, so once [LINK_DEADLINE_SECONDS] have passed and at least one
     * stream is known the search is stopped and what was found is returned. The app prefers
     * [startLinkSearch] and [pollLinkSearch], which report streams while the search still runs.
     */
    fun loadLinks(providerName: String, data: String): PlayableLinks {
        SidecarLog.debug { "loadLinks provider=$providerName data=${data.take(MAX_LOGGED_DATA)}" }
        val id = linkSearches.start(providerName, data)
        val links = mutableListOf<ExtractorLink>()
        val subtitles = mutableListOf<SubtitleFile>()
        var fromLink = 0
        var fromSubtitle = 0
        val startedAt = System.nanoTime()
        while (true) {
            val update = linkSearches.poll(id, fromLink, fromSubtitle, BLOCKING_POLL_MS)
            links += update.links
            subtitles += update.subtitles
            fromLink = update.nextLink
            fromSubtitle = update.nextSubtitle
            if (update.done) {
                val failure = update.failure
                if (failure != null && links.isEmpty()) error(failure)
                return PlayableLinks(update.success || links.isNotEmpty(), links, subtitles)
            }
            val waited = TimeUnit.NANOSECONDS.toSeconds(System.nanoTime() - startedAt)
            if (waited >= LINK_DEADLINE_SECONDS && links.isNotEmpty()) {
                linkSearches.cancel(id)
                SidecarLog.warn("$providerName: stopped collecting after ${waited}s; hosts that had not answered were left out")
                return PlayableLinks(true, links, subtitles)
            }
        }
    }

    /** Starts looking for the streams of a title and returns the id of the search at once. */
    fun startLinkSearch(providerName: String, data: String): String {
        SidecarLog.debug { "startLinkSearch provider=$providerName data=${data.take(MAX_LOGGED_DATA)}" }
        return linkSearches.start(providerName, data)
    }

    /** The streams and subtitles search [id] found after the given positions. */
    fun pollLinkSearch(id: String, fromLink: Int, fromSubtitle: Int, waitMs: Long): LinkSearchUpdate =
        linkSearches.poll(id, fromLink, fromSubtitle, waitMs)

    /** Stops search [id]. */
    fun cancelLinkSearch(id: String) = linkSearches.cancel(id)

    fun openVideoInterceptor(linkNode: JsonNode): OpenedInterceptor? =
        videoInterception.openVideoInterceptor(linkNode)

    fun openDirectTlsClient(): OpenedInterceptor =
        videoInterception.openDirectTlsClient()

    fun interceptedFetch(
        id: String,
        url: String,
        headers: List<Pair<String, String>>,
        range: String?,
    ): InterceptedResponseHead = videoInterception.interceptedFetch(id, url, headers, range)

    fun readInterceptedBody(bodyId: String, max: Int): InterceptedBodyChunk =
        videoInterception.readBody(bodyId, max)

    fun closeInterceptedBody(bodyId: String) = videoInterception.closeBody(bodyId)

    fun closeVideoInterceptor(id: String) = videoInterception.closeVideoInterceptor(id)

    fun startVerifierJob(linkNode: JsonNode): StartedVerifierJob? =
        videoInterception.startVerifierJob(linkNode)

    fun cancelVerifierJob(id: String) = videoInterception.cancelVerifierJob(id)

    /** Resolves a hoster URL through the library's extractor registry. */
    fun extract(url: String, referer: String?): PlayableLinks = runBlocking {
        SidecarLog.debug { "extract url=$url referer=$referer" }
        val links = java.util.Collections.synchronizedList(mutableListOf<ExtractorLink>())
        val subtitles = java.util.Collections.synchronizedList(mutableListOf<SubtitleFile>())
        val matched = com.lagradost.cloudstream3.utils.loadExtractor(url, referer, { subtitles.add(it) }, { links.add(it) })
        SidecarLog.debug { "extract url=$url matched=$matched streams=${links.size}" }
        PlayableLinks(matched, links.toList(), subtitles.toList())
    }

    private fun findProvider(name: String): MainAPI =
        APIHolder.allProviders.firstOrNull { it.name == name }
            ?: error("provider not loaded: $name")

    internal fun describe(api: MainAPI): ProviderInfo {
        val entries = if (api.hasMainPage) {
            api.mainPage.map { MainPageEntry(it.name, it.data, it.horizontalImages) }
        } else {
            emptyList()
        }
        val plugin = api.sourcePlugin?.let { ExtensionLoader.plugins[it] } as? com.lagradost.cloudstream3.plugins.Plugin
        return ProviderInfo(
            api.name, api.mainUrl, api.lang, api.supportedTypes.map { it.name }, api.hasMainPage, entries,
            hasSettings = plugin?.openSettings != null,
            sequentialMainPage = api.sequentialMainPage,
            sequentialMainPageDelay = api.sequentialMainPageDelay,
        )
    }
}
