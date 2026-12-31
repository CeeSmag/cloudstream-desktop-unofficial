@file:JvmName("RefusedByName")

package com.example.byname.refused

import okhttp3.OkHttpClient
import org.mozilla.javascript.Context
import java.io.Reader
import java.net.URI
import java.net.URL
import java.security.Provider
import java.security.Security
import java.util.TimeZone
import java.util.concurrent.Executors
import java.util.logging.Logger
import javax.net.ssl.SSLContext
import kotlin.reflect.KFunction0
import kotlin.reflect.KFunction1

/** A made-up plugin that has the JDK make objects by name, or reaches by reflection what a call of its own would not get. */

@JvmField
var outsideFile = ""

private const val READER = "java.io.FileReader"

/** Its services pass the JDK's own question whether they belong to the provider. */
@Suppress("DEPRECATION")
private class OwnProvider : Provider("MadeUp", 1.0, "made up") {
    fun with(service: Service): Service = service.also(::putService)
}

private class OwnService(provider: Provider) : Provider.Service(provider, "Bean", "Any", READER, null, null) {
    override fun newInstance(parameter: Any?): Any = super.newInstance(parameter)
}

private fun service(): Provider.Service = OwnProvider().run { with(Provider.Service(this, "Bean", "Any", READER, null, null)) }

private fun outsidePath() = URI(outsideFile).path

private fun textOf(reader: Any): String = (reader as Reader).use { it.readText() }

fun readerByService(): Any? = textOf(service().newInstance(outsidePath()))

fun readerByOwnService(): Any? = textOf(OwnProvider().run { with(OwnService(this)) }.newInstance(outsidePath()))

fun readerByReflectedService(): Any? =
    textOf(Provider.Service::class.java.getMethod("newInstance", Any::class.java).invoke(service(), outsidePath()))

/** A provider of the JDK finds its classes itself, past the plugin's class loader. */
fun readerByProviderOfTheJdk(): Any? {
    val provider = Security.getProviders().first()
    provider.put("Bean.MadeUp", READER)
    try {
        return textOf(provider.getService("Bean", "MadeUp").newInstance(outsidePath()))
    } finally {
        provider.remove("Bean.MadeUp")
    }
}

/** The JDK's security has settings of its own; one names the file that random seeds are read from. */
fun securitySetting(): Any? {
    Security.setProperty("made.up.setting", "1")
    return Security.getProperty("made.up.setting") ?: throw SecurityException("left out")
}

/** None of the JDK's first ones takes settings; the one that does would load a library with them. */
fun configured(): Any? = try {
    Security.getProviders().first().configure("made up")
} catch (unsupported: UnsupportedOperationException) {
    "it was asked"
}

fun reflectedZone(): Any? = TimeZone::class.java.getMethod("getDefault").invoke(null)

fun reflectedPool(): Any? = Executors::class.java.getMethod("newCachedThreadPool").invoke(null)

fun reflectedClient(): Any? = OkHttpClient.Builder::class.java.getMethod("build").invoke(OkHttpClient.Builder())

fun referredZone(): Any? = (TimeZone::getDefault as KFunction0<*>).call()

/** What a plugin's own call would leave out, its reflection does not get either. */
fun reflectedProviderForAll(): Any? = try {
    Security::class.java.getMethod("addProvider", Provider::class.java).invoke(null, OwnProvider())
} finally {
    Security.removeProvider("MadeUp")
}

fun reflectedTlsDefault(): Any? =
    SSLContext::class.java.getMethod("setDefault", SSLContext::class.java).invoke(null, SSLContext.getDefault()) ?: "done"

fun reflectedAddressFactory(): Any? = URL::class.java.methods.single { it.name == "setURLStreamHandlerFactory" }.invoke(null, null) ?: "done"

fun reflectedRootLogger(): Any? = Logger::class.java.getMethod("getHandlers").invoke(Logger.getLogger(""))

fun referredZoneForAll(): Any? = (TimeZone::setDefault as KFunction1<TimeZone, Unit>).call(TimeZone.getTimeZone("UTC")).also { TimeZone.setDefault(null) }

fun zoneOfScript(): Any? {
    val context = Context.enter()
    try {
        return Context.toString(context.evaluateString(context.initStandardObjects(), "java.util.TimeZone.getDefault().getID()", "made-up", 1, null))
    } finally {
        Context.exit()
    }
}
