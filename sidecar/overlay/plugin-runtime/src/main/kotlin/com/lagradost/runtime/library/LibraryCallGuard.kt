package com.lagradost.runtime.library

import com.lagradost.common.logging.AppLogger
import com.lagradost.runtime.loader.PluginTrust
import com.lagradost.runtime.loader.stubs.InetAddressStub
import com.lagradost.runtime.loader.stubs.ReflectionStub
import com.lagradost.runtime.loader.stubs.URLStub
import java.io.InputStream
import java.lang.reflect.Constructor
import java.lang.reflect.Member
import java.net.InetAddress
import java.net.URL

/**
 * What [LibraryWeaver] has the libraries ask before they call, read or write a member by reflection.
 *
 * The rule is that of the plugin's own reflection ([ReflectionStub.isReflectionAllowed]): a member a
 * plugin may not reach itself, no library reaches for it. Members open to everybody are let through
 * at once; only for the others is it looked up who is asking. Stateless.
 */
object LibraryCallGuard {

    /** The app's own packages, whose data classes its replies are made of. */
    private val OWN_PACKAGES = listOf("sidecar.", "com.lagradost.common.", "com.lagradost.runtime.")

    /** Before a member is called, read or written. */
    @JvmStatic
    fun check(member: Member) = require(member.declaringClass, if (member is Constructor<*>) CONSTRUCTOR else member.name)

    /** Before an object of [type] is made. */
    @JvmStatic
    fun check(type: Class<*>) = require(type, CONSTRUCTOR)

    /** Before a script gets to see the members of [type]; Rhino then goes on with its superclass. */
    @JvmStatic
    fun checkMembers(type: Class<*>) = require(type, null)

    /** Before a class is made that extends or implements these. */
    @JvmStatic
    fun checkParents(types: Array<Class<*>>) = types.forEach { require(it, null) }

    /** Opens an address as the plugin's own call would: over the guarded HTTP client, and no files. */
    @JvmStatic
    fun openStream(address: URL): InputStream =
        if (PluginTrust.callerIsTrusted()) address.openStream() else URLStub.openStream(address)

    @JvmStatic
    fun getByName(host: String?): InetAddress =
        if (PluginTrust.callerIsTrusted()) InetAddress.getByName(host) else InetAddressStub.getByName(host)

    private fun require(type: Class<*>, member: String?) {
        if (ReflectionStub.isReflectionAllowed(type, member) || PluginTrust.callerIsTrusted()) return
        // The app makes its own replies with the same libraries, on threads no plugin is running on.
        if (OWN_PACKAGES.any { type.name.startsWith(it) } && !PluginTrust.isPluginRunning()) return
        val name = if (member == null) type.name else "${type.name}.$member"
        AppLogger.w("Plugin Security: Blocked a library's access to $name")
        throw SecurityException("Plugin Security: '$name' is closed to plugins, also through a library.")
    }

    private const val CONSTRUCTOR = "<init>"
}
