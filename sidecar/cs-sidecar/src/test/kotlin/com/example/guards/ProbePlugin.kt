package com.example.guards

import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.plugins.CloudstreamPlugin
import com.lagradost.cloudstream3.plugins.BasePlugin
import org.mozilla.javascript.Context

/** A made-up plugin whose providers are named after what its scripts got. */
@CloudstreamPlugin
class ProbePlugin : BasePlugin() {
    override fun load() {
        registerMainAPI(Answer("ordinary: " + script("[1, 2].join('+')")))
        val runtime = listOf("java", "lang", "Runtime").joinToString(".")
        registerMainAPI(Answer("closed: " + script("$runtime.getRuntime().availableProcessors() > 0")))
    }

    private fun script(code: String): String {
        val context = Context.enter()
        try {
            context.optimizationLevel = -1
            return Context.toString(context.evaluateString(context.initStandardObjects(), code, "made-up", 1, null))
        } catch (failure: Exception) {
            return "refused"
        } finally {
            Context.exit()
        }
    }
}

class Answer(answer: String) : MainAPI() {
    override var name = answer
    override var mainUrl = "https://example.test"
}
