package com.lagradost.runtime.loader.stubs

import com.lagradost.common.logging.AppLogger
import com.lagradost.runtime.loader.PluginTrust
import java.io.InputStream
import java.io.PrintStream
import java.net.URL
import java.net.URLStreamHandlerFactory
import java.security.Provider
import java.security.Security
import java.util.Locale
import java.util.TimeZone
import java.util.concurrent.ConcurrentHashMap
import java.util.logging.Filter
import java.util.logging.Handler
import java.util.logging.Level
import java.util.logging.Logger
import java.util.ResourceBundle
import javax.net.ssl.SSLContext

/**
 * Stands in for settings of the whole JVM that anybody can change: the security providers and the TLS
 * default under the app's own HTTPS, the standard streams, language and time zone, how addresses are
 * opened, and the loggers of the app and its libraries.
 *
 * What an untrusted plugin sets is left out, as [SystemPropertyStub] does it, and the answer is what the
 * JDK says when there is nothing to do. Plugins written for Android put a crypto provider in at their
 * start, for one, and have to load without. `JdkSurfaceTest` looks through the JDK for more of this kind.
 */
object ProcessSettingsStub {

    /** What the JDK answers for a provider that is there already. */
    private const val NOT_ADDED = -1

    /** What was named in the log; there are only as many as this file names. */
    private val named: MutableSet<String> = ConcurrentHashMap.newKeySet()

    @JvmStatic
    fun insertProviderAt(provider: Provider?, position: Int): Int =
        if (isLeftOut(PROVIDERS)) NOT_ADDED else Security.insertProviderAt(provider, position)

    @JvmStatic
    fun addProvider(provider: Provider?): Int = if (isLeftOut(PROVIDERS)) NOT_ADDED else Security.addProvider(provider)

    @JvmStatic
    fun removeProvider(name: String?) {
        if (!isLeftOut(PROVIDERS)) Security.removeProvider(name)
    }

    @JvmStatic
    fun setDefault(context: SSLContext?) {
        if (!isLeftOut("the TLS default")) SSLContext.setDefault(context)
    }

    @JvmStatic
    fun setDefault(locale: Locale) {
        if (!isLeftOut(LANGUAGE)) Locale.setDefault(locale)
    }

    @JvmStatic
    fun setDefault(category: Locale.Category, locale: Locale) {
        if (!isLeftOut(LANGUAGE)) Locale.setDefault(category, locale)
    }

    @JvmStatic
    fun setDefault(zone: TimeZone?) {
        if (!isLeftOut("the default time zone")) TimeZone.setDefault(zone)
    }

    @JvmStatic
    fun setURLStreamHandlerFactory(factory: URLStreamHandlerFactory?) {
        if (!isLeftOut("how addresses are opened")) URL.setURLStreamHandlerFactory(factory)
    }

    /** For calls of `Thread`, which plugins have [ThreadStub] for: what is told of a thread that failed. */
    internal fun setDefaultUncaughtExceptionHandler(handler: Thread.UncaughtExceptionHandler?) {
        if (!isLeftOut("what hears of failed threads")) Thread.setDefaultUncaughtExceptionHandler(handler)
    }

    @JvmStatic
    fun setIn(stream: InputStream?) {
        if (!isLeftOut(STREAMS)) System.setIn(stream)
    }

    @JvmStatic
    fun setOut(stream: PrintStream?) {
        if (!isLeftOut(STREAMS)) System.setOut(stream)
    }

    @JvmStatic
    fun setErr(stream: PrintStream?) {
        if (!isLeftOut(STREAMS)) System.setErr(stream)
    }

    // Loggers: a plugin does with its own what it likes. Those of others would show it what they log, and
    // so would one above them, which gets what goes to all below.

    @JvmStatic
    fun addHandler(logger: Logger, handler: Handler?) {
        if (!isLeftOut(logger)) logger.addHandler(handler)
    }

    @JvmStatic
    fun removeHandler(logger: Logger, handler: Handler?) {
        if (!isLeftOut(logger)) logger.removeHandler(handler)
    }

    @JvmStatic
    fun getHandlers(logger: Logger): Array<Handler> = if (isLeftOut(logger)) emptyArray() else logger.handlers

    @JvmStatic
    fun setLevel(logger: Logger, level: Level?) {
        if (!isLeftOut(logger)) logger.level = level
    }

    @JvmStatic
    fun setFilter(logger: Logger, filter: Filter?) {
        if (!isLeftOut(logger)) logger.filter = filter
    }

    @JvmStatic
    fun setUseParentHandlers(logger: Logger, isUsed: Boolean) {
        if (!isLeftOut(logger)) logger.useParentHandlers = isUsed
    }

    @JvmStatic
    fun setParent(logger: Logger, parent: Logger?) {
        if (!isLeftOut(logger)) logger.parent = parent
    }

    @JvmStatic
    fun setResourceBundle(logger: Logger, bundle: ResourceBundle?) {
        if (!isLeftOut(logger)) logger.resourceBundle = bundle
    }

    private fun isLeftOut(logger: Logger): Boolean = !LoggerNames.isFree(logger.name) && isLeftOut("the loggers of the app")

    private fun isLeftOut(what: String): Boolean {
        if (PluginTrust.callerIsTrusted()) return false
        if (named.add(what)) AppLogger.i("Plugin Security: Left out a change of $what, which belongs to the whole program")
        return true
    }

    private const val PROVIDERS = "the security providers"
    private const val LANGUAGE = "the default language"
    private const val STREAMS = "the standard streams"
}
