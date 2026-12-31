package sidecar.plugindata

import com.fasterxml.jackson.module.kotlin.treeToValue
import sidecar.CallRunner
import sidecar.DebugLineFilter
import sidecar.ExtensionPathJail
import sidecar.Request
import sidecar.RequestHandler
import sidecar.SidecarLog
import sidecar.replyMapper
import java.io.File
import java.io.PrintStream
import kotlin.system.exitProcess

/**
 * The process that hands a plugin's stored data over when the viewer trusts the plugin or takes that back.
 * One runs per data folder, each with the rights of the plugins of that folder, so nothing with the viewer's
 * full rights ever reads or writes where untrusted plugins can put things.
 *
 * It loads no plugin and no native library out of the folder, and starts without what plugins need.
 */
internal object PluginDataMain {
    /** Set by the app (`SidecarLaunchConfig::for_plugin_data`). */
    private const val PROPERTY = "cloudstream.plugin.data.only"

    val isWanted: Boolean get() = System.getProperty(PROPERTY) == "true"

    /** Answers the app until it closes our input. */
    fun serve() {
        val protocolOut = PrintStream(System.out, true, "UTF-8")
        System.setErr(PrintStream(DebugLineFilter(System.err), true, "UTF-8"))
        System.setOut(System.err)
        val root = File(requireNotNull(System.getProperty("cloudstream.data.dir")) { "no data folder" })
        val calls = CallRunner(PluginDataRequests(root), protocolOut::println)
        SidecarLog.info("ready to hand over stored data")
        System.`in`.bufferedReader().lineSequence().forEach(calls::accept)
        exitProcess(0)
    }
}

/** The methods of that process. The app makes one call after the other. */
internal class PluginDataRequests(private val root: File, private val limits: PageLimits = PageLimits()) : RequestHandler {
    private var export: Iterator<DataPage>? = null
    private var import: ((DataPage) -> Unit)? = null

    @Synchronized
    override fun handle(request: Request): Any? {
        val params = request.params
        val isFirst = params["first"]?.asBoolean() ?: false
        return when (request.method) {
            "ping" -> "pong"
            "set_debug_logging" -> null.also { SidecarLog.debugEnabled = params["enabled"]?.asBoolean() ?: false }
            "export_plugin_data" -> {
                if (isFirst) export = dataOf(params["path"].asText()).pages(params["withUnknown"].asBoolean(), limits)
                // A process that was started again in the middle must not go on as if it had begun.
                checkNotNull(export) { "no export has begun" }.next()
            }
            "import_plugin_data" -> {
                if (isFirst) import = dataOf(params["path"].asText()).importer()
                checkNotNull(import) { "no import has begun" }(replyMapper.treeToValue<DataPage>(params["page"]))
                null
            }
            "delete_plugin_data" -> dataOf(params["path"].asText()).delete().let { null }
            else -> error("unknown method: ${request.method}")
        }
    }

    private fun dataOf(path: String): PluginData {
        val file = ExtensionPathJail.requireInsideExtensions(path)
        return PluginData(root, PluginNames.of(file), ExtensionPathJail.hostExtensionsDir(root))
    }
}
