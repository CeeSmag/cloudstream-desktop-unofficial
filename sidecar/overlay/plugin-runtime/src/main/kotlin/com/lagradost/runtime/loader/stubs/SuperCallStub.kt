package com.lagradost.runtime.loader.stubs

import com.lagradost.common.logging.AppLogger
import com.lagradost.runtime.loader.PluginTrust

/**
 * Asked before a plugin's class calls the member of its parent (`super.newInstance(...)`) that has a
 * stand-in for ordinary calls. A stand-in cannot make such a call, so an untrusted plugin has none.
 */
object SuperCallStub {

    @JvmStatic
    fun check(member: String) {
        if (PluginTrust.callerIsTrusted()) return
        AppLogger.w("Plugin Security: Blocked the call of '$member' of a parent class")
        throw SecurityException("Plugin Security: '$member' of a parent class is not open to plugins.")
    }
}
