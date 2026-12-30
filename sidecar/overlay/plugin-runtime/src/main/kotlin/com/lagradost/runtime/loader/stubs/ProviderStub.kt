package com.lagradost.runtime.loader.stubs

import com.lagradost.common.logging.AppLogger
import com.lagradost.runtime.loader.PluginTrust
import java.security.Provider

/**
 * Stands in for what a security provider does by name: a service makes an object of the class it was
 * given the name of, and some providers load a native library that their settings name.
 *
 * An untrusted plugin gets neither. Its own provider still works where the JDK asks it
 * (`MessageDigest.getInstance(name, provider)`), because there the object must be what was asked for.
 */
object ProviderStub {

    @JvmStatic
    fun newInstance(service: Provider.Service, parameter: Any?): Any? {
        requireTrusted("making a '${service.className}' through a security provider")
        return service.newInstance(parameter)
    }

    @JvmStatic
    fun configure(provider: Provider, settings: String?): Provider {
        requireTrusted("configuring the security provider '${provider.name}'")
        return provider.configure(settings)
    }

    private fun requireTrusted(what: String) {
        if (PluginTrust.callerIsTrusted()) return
        AppLogger.w("Plugin Security: Blocked $what")
        throw SecurityException("Plugin Security: $what is not open to plugins.")
    }
}
