package sidecar

import android.webkit.CookieManager
import com.fasterxml.jackson.databind.JsonNode
import com.lagradost.runtime.loader.PluginSecurityDeniedException
import com.lagradost.runtime.loader.stubs.URLStub
import com.lagradost.runtime.security.PluginSecurityBlockedException
import com.lagradost.runtime.security.PluginSecurityVerifier
import com.lagradost.runtime.security.RequiresPermissionException
import sidecar.plugindata.OpenedSettings
import sidecar.plugindata.OpenedSettingsWatch
import sidecar.plugindata.PluginDataMain
import sidecar.settingsui.PluginCookies
import sidecar.settingsui.PluginSettingsUiHost
import java.io.File
import java.io.InputStream
import java.io.PrintStream
import kotlin.system.exitProcess

/** What Java is told about the program, in whose folder the app starts it (`scripts/sidecar_runtime.py`). */
private const val JAVA_OPTIONS = "java.options"

/** Longest part of a request's parameters written to the log. */
private const val MAX_LOGGED_PARAMS = 300

/**
 * Protocol: one JSON object per line on stdin, one JSON reply per line on stdout, in the order calls
 * finish (matched by id; see [CallRunner]). Logs go to stderr.
 */
fun main() {
    if (PluginDataMain.isWanted) return PluginDataMain.serve()
    val protocolOut = PrintStream(System.out, true, "UTF-8")
    // Debug output of plugins is dropped here unless the app switched debug logging on.
    System.setErr(PrintStream(DebugLineFilter(System.err), true, "UTF-8"))
    System.setOut(System.err) // plugins may println; keep stdout clean for the protocol
    // Nobody else reads the app's requests, or puts a stream with requests of their own in their place.
    val requests = System.`in`.bufferedReader()
    System.setIn(InputStream.nullInputStream())
    installRuntime()
    val service = ProviderService()
    val settings = PluginSettingsHost()
    val settingsUi = PluginSettingsUiHost()
    val calls = CallRunner(SidecarRequests(service, settings, settingsUi), protocolOut::println)
    if (!isClassArchiveUsed()) SidecarLog.warn("the class archive is missing or does not fit, so it is not used; every plugin starts slower")
    SidecarLog.info("ready")
    generateSequence(requests::readLine).forEach(calls::accept)
    // The app closed our input: it is gone. Plugin threads would keep this process alive for ever,
    // holding the plugin files open, so end it here.
    settingsUi.shutdown()
    SidecarLog.info("input closed, exiting")
    exitProcess(0)
}

/**
 * What plugins and the library need before the first call: TLS, the network guard, Cloudflare
 * checks, NewPipe's downloader for the YouTube extractor, and the cookies of plugins' web pages.
 * Runs before any call thread starts.
 */
internal fun installRuntime() {
    CloudflareSetup.installTlsProvider()
    URLStub.installNetworkGuard()
    CloudflareSetup.install()
    NewPipeSetup.install()
    DeserializationAudit.install()
    CookieManager.desktopCookies = PluginCookies.shared
}

/** A request's parameters for the debug log; secrets and stream addresses are left out. */
internal fun loggedParams(method: String, params: JsonNode): String = when (method) {
    "save_plugin_settings" -> {
        val keys = params["changes"]?.mapNotNull { it["key"]?.asText() }.orEmpty()
        "{path=${params["path"]?.asText()?.substringAfterLast('/')?.substringAfterLast('\\')}, keys=$keys}"
    }
    "input_plugin_settings_ui" -> {
        val kind = params["kind"]?.asText().orEmpty()
        val textLen = params["text"]?.takeUnless { it.isNull }?.asText()?.length ?: 0
        "{sessionId=${params["sessionId"]?.asText()}, kind=$kind, textLen=$textLen}"
    }
    "open_video_interceptor", "start_verifier_job" ->
        "{source=${params["link"]?.get("source")?.asText()}}"
    "intercepted_fetch" ->
        "{id=${params["id"]?.asText()}, range=${params["range"]?.asText()}}"
    else -> params.toString().take(MAX_LOGGED_PARAMS)
}

/** The sidecar's methods; each runs on a call thread of [CallRunner]. */
private class SidecarRequests(
    private val service: ProviderService,
    private val settings: PluginSettingsHost,
    private val settingsUi: PluginSettingsUiHost,
) : RequestHandler {
    private val opened = OpenedSettingsWatch(System.getProperty("cloudstream.data.dir")?.let { OpenedSettings(File(it)) })

    override fun handle(request: Request): Any? {
        if (request.method == "load_extension") opened.runs(request.params["path"].asText())
        try {
            return answer(request)
        } finally {
            opened.look()
        }
    }

    private fun answer(request: Request): Any? {
        val params = request.params
        return when (request.method) {
            "plugin_settings" -> settings.list(params["path"].asText())
            "save_plugin_settings" -> settings.save(params["path"].asText(), params["changes"]).let { null }
            "open_plugin_settings_ui" -> settingsUi.open(params)
            "input_plugin_settings_ui" -> settingsUi.input(params)
            "poll_plugin_settings_ui" -> settingsUi.poll(params)
            "close_plugin_settings_ui" -> settingsUi.close(params)
            else -> dispatch(service, request.method, params)
        }
    }
}

/** Java goes on without an archive it cannot use, and says nothing. True where there should be none. */
private fun isClassArchiveUsed(): Boolean {
    val options = File(JAVA_OPTIONS).takeIf(File::isFile)?.readText().orEmpty()
    return "SharedArchiveFile" !in options || "sharing" in System.getProperty("java.vm.info").orEmpty()
}

/** Shapes an exception for the JSON-RPC error envelope, attaching structured security violations when present. */
internal fun encodeError(failure: Throwable): Map<String, Any?> {
    val base = LinkedHashMap<String, Any?>()
    base["type"] = failure.javaClass.simpleName
    base["message"] = failure.message
    when (failure) {
        is PluginSecurityBlockedException ->
            base["violations"] = failure.violations.take(PluginSecurityVerifier.MAX_REPORTED_VIOLATIONS)
        is RequiresPermissionException ->
            base["violations"] = listOfNotNull(failure.message)
        is PluginSecurityDeniedException ->
            base["violations"] = listOf("Disallowed class '${failure.blockedClass}'")
    }
    return base
}

/** Null, only where the app allows it with `mayStartAfresh`: converted, but start this process afresh and ask again. */
private fun loadExtension(service: ProviderService, params: JsonNode): List<ProviderInfo>? {
    val path = params["path"].asText()
    val isTrusted = params["trusted"]?.asBoolean() ?: false
    val mayStartAfresh = params["mayStartAfresh"]?.asBoolean() ?: false
    return if (mayStartAfresh && service.convertsAtACost(path, isTrusted)) null else service.loadExtension(path, isTrusted)
}

private fun dispatch(service: ProviderService, method: String, params: JsonNode): Any? = when (method) {
    "ping" -> "pong"
    "set_debug_logging" -> {
        SidecarLog.debugEnabled = params["enabled"]?.asBoolean() ?: false
        SidecarLog.info("debug logging is now ${if (SidecarLog.debugEnabled) "on" else "off"}")
        null
    }
    "load_extension" -> loadExtension(service, params)
    "unload_extension" -> {
        service.unloadExtension(params["path"].asText())
        null
    }
    "search" -> service.search(params["provider"].asText(), params["query"].asText(), params["page"]?.asInt() ?: 1)
    "main_page" -> service.mainPage(
        params["provider"].asText(), params["page"]?.asInt() ?: 1,
        MainPageEntry(params["name"].asText(), params["data"].asText(), params["horizontal"]?.asBoolean() ?: false),
    )
    "load" -> service.load(params["provider"].asText(), params["url"].asText())
    "load_links" -> service.loadLinks(params["provider"].asText(), params["data"].asText())
    "start_link_search" -> service.startLinkSearch(params["provider"].asText(), params["data"].asText())
    "poll_link_search" -> service.pollLinkSearch(
        params["id"].asText(), params["fromLink"]?.asInt() ?: 0, params["fromSubtitle"]?.asInt() ?: 0,
        params["waitMs"]?.asLong() ?: 0L,
    )
    "cancel_link_search" -> service.cancelLinkSearch(params["id"].asText())
    "open_video_interceptor" -> service.openVideoInterceptor(params["link"])
    "open_direct_tls_client" -> service.openDirectTlsClient()
    "intercepted_fetch" -> service.interceptedFetch(
        params["id"].asText(),
        params["url"].asText(),
        parseHeaderPairs(params["headers"]),
        params["range"]?.takeUnless { it.isNull }?.asText(),
    )
    "read_body" -> service.readInterceptedBody(
        params["bodyId"].asText(),
        params["max"]?.asInt() ?: MAX_BODY_CHUNK_BYTES,
    )
    "close_body" -> {
        service.closeInterceptedBody(params["bodyId"].asText())
        null
    }
    "close_video_interceptor" -> {
        service.closeVideoInterceptor(params["id"].asText())
        null
    }
    "start_verifier_job" -> service.startVerifierJob(params["link"])
    "cancel_verifier_job" -> {
        service.cancelVerifierJob(params["id"].asText())
        null
    }
    "extract" -> service.extract(params["url"].asText(), params["referer"]?.asText())
    "take_added_repositories" -> AddedRepositories.take().map {
        mapOf("name" to it.name, "url" to it.url, "iconUrl" to it.iconUrl)
    }
    else -> error("unknown method: $method")
}
