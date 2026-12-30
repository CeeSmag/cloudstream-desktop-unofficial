package com.lagradost.runtime.loader.stubs

import com.lagradost.common.logging.AppLogger
import com.lagradost.runtime.loader.PluginTrust
import java.security.Security
import java.util.Properties

/**
 * Stands in for changes of the system properties. They belong to the whole program (its data folder is
 * one, the classes the JDK makes by name are others), so what an untrusted plugin sets is left out. It
 * could not read them back either: `System.getProperty` tells it only a few made-up ones.
 *
 * The same goes for the settings of the JDK's security: one names the file random seeds are read from.
 */
object SystemPropertyStub {

    @JvmStatic
    fun setProperty(key: String, value: String): String? {
        if (PluginTrust.callerIsTrusted()) return System.setProperty(key, value)
        leftOut(key)
        return null
    }

    @JvmStatic
    fun clearProperty(key: String): String? {
        if (PluginTrust.callerIsTrusted()) return System.clearProperty(key)
        leftOut(key)
        return null
    }

    @JvmStatic
    fun setProperties(properties: Properties?) {
        if (PluginTrust.callerIsTrusted()) System.setProperties(properties) else leftOut("all")
    }

    @JvmStatic
    fun setSecurityProperty(key: String, value: String) {
        if (PluginTrust.callerIsTrusted()) Security.setProperty(key, value) else leftOut(key)
    }

    private fun leftOut(key: String) = AppLogger.i("Plugin Security: Left out a change of the property '$key'")
}
