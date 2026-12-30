package com.lagradost.runtime.library

import com.lagradost.common.logging.AppLogger
import com.lagradost.runtime.loader.PluginTrust
import com.lagradost.runtime.loader.stubs.InetAddressStub
import com.lagradost.runtime.loader.stubs.ReflectionStub
import com.lagradost.runtime.loader.stubs.URLStub
import com.lagradost.runtime.security.PluginSecurityPolicy
import okhttp3.Route
import okhttp3.internal.connection.ConnectPlan
import java.io.IOException
import java.io.InputStream
import java.lang.reflect.Constructor
import java.lang.reflect.Member
import java.net.InetAddress
import java.net.Proxy
import java.net.URL

/**
 * What [LibraryWeaver] has the libraries ask before they call, read or write a member by reflection.
 *
 * The rule is that of the plugin's own reflection ([ReflectionStub.isReflectionAllowed]): a member a
 * plugin may not reach itself, no library reaches for it. Members open to everybody are let through
 * at once; only for the others is it looked up who is asking. Stateless.
 */
object LibraryCallGuard {

    /** The app's own data classes: what its replies are made of, and what it keeps. */
    private val OWN_PACKAGES = listOf("sidecar.", "com.lagradost.common.storage.")

    /** Before a member is called, read or written. */
    @JvmStatic
    fun check(member: Member) {
        if (!ReflectionStub.isReflectionAllowed(member)) requireNoPlugin(member.declaringClass, if (member is Constructor<*>) CONSTRUCTOR else member.name)
    }

    /** The same for Rhino's helper that makes objects: the parts of the engine are its own affair. */
    @JvmStatic
    fun checkOfScripts(member: Member) {
        if (!member.declaringClass.name.startsWith("org.mozilla.")) check(member)
    }

    /** The same for exceptions, which coroutines make a copy of to add where it was waited for. */
    @JvmStatic
    fun checkOfCopies(member: Member) {
        if (!Throwable::class.java.isAssignableFrom(member.declaringClass)) check(member)
    }

    /** Before an object of [type] is made. */
    @JvmStatic
    fun check(type: Class<*>) = require(type, CONSTRUCTOR)

    /** Before a script gets to see the members of [type]; Rhino then goes on with its superclass. */
    @JvmStatic
    fun checkMembers(type: Class<*>) = require(type, null)

    /** Before a class is made that extends or implements these. */
    @JvmStatic
    fun checkParents(types: Array<Class<*>>) = types.forEach { require(it, null) }

    /**
     * Before a library finds a class by the name in its data. A name the program itself does not know
     * is one of the plugin's own classes, or nobody's.
     */
    @JvmStatic
    fun checkName(name: String) {
        val plain = name.trimStart('[').let { if (it.length < name.length) it.removePrefix("L").removeSuffix(";") else it }
        if (PluginSecurityPolicy.isClassAllowed(plain) || PluginTrust.callerIsTrusted() || !isOfTheProgram(plain)) return
        AppLogger.w("Plugin Security: Blocked a library's search for $plain")
        throw ClassNotFoundException("Plugin Security: '$plain' is closed to plugins, also through a library.")
    }

    /**
     * The same for Rhino, which also looks for its own parts by name. When its compiler is refused it
     * interprets every script instead, at half the speed and without a word.
     */
    @JvmStatic
    fun checkNameOfScripts(name: String) {
        if (!PluginSecurityPolicy.isClassAllowed(name) && callerOfLibrary() !in SCRIPT_ENGINE) checkName(name)
    }

    /**
     * Before the script compiler makes a class of bytes, which no verifier has seen: they must come from
     * where it has just been told to compile a script.
     */
    @JvmStatic
    fun checkCompiled(@Suppress("UNUSED_PARAMETER") bytes: Any?) {
        if (callerOfLibrary() == SCRIPT_CONTEXT || PluginTrust.callerIsTrusted()) return
        AppLogger.w("Plugin Security: Blocked a class made of bytes by way of the script compiler")
        throw SecurityException("Plugin Security: the script compiler is closed to plugins.")
    }

    /** The program's class that called the library method which asks here, or `null` for one of a plugin. */
    private fun callerOfLibrary(): String? = STACK.walk { frames ->
        val caller = frames.map { it.declaringClass }.dropWhile { it == LibraryCallGuard::class.java }.skip(1).findFirst().orElse(null)
        caller?.takeIf { it.classLoader === LibraryCallGuard::class.java.classLoader }?.name
    }

    private fun isOfTheProgram(name: String): Boolean = try {
        Class.forName(name, false, LibraryCallGuard::class.java.classLoader)
        true
    } catch (unknown: ClassNotFoundException) {
        false
    }

    /** Before a library opens an address, which may name a file. */
    @JvmStatic
    fun checkAddress(address: URL) {
        if (address.protocol in WEB || PluginTrust.callerIsTrusted()) return
        throw SecurityException("Plugin Security: '${address.protocol}:' addresses are closed to plugins, also through a library.")
    }

    /** Before a library has the system open an address, with whatever program belongs to it. */
    @JvmStatic
    fun checkOpened(address: String) {
        if (PluginTrust.callerIsTrusted()) return
        AppLogger.w("Plugin Security: Blocked a library that would have the system open an address")
        throw SecurityException("Plugin Security: having the system open '${address.substringBefore(':')}:' addresses is closed to plugins.")
    }

    /** Before a library looks a host up: refuses the names the plugin's own lookup refuses. */
    @JvmStatic
    fun checkHost(host: String?) {
        if (!PluginTrust.callerIsTrusted()) InetAddressStub.getByName(host)
    }

    /**
     * Before OkHttp connects: nothing goes to this computer or the home network. Judged by the address
     * itself, so it does not matter who resolved it. Behind the system's proxy the address is that of the
     * proxy, which no plugin can choose; then the host's name is judged.
     *
     * @throws IOException the way OkHttp expects a failed connection: anything else would end the thread
     *   that connects, and the call would wait for it for ever
     */
    @JvmStatic
    fun checkConnection(plan: ConnectPlan) {
        if (!PluginTrust.callerIsTrusted()) URLStub.refusedAsFailure { requirePublic(plan.route) }
    }

    private fun requirePublic(route: Route) {
        val host = route.address.url.host
        if (route.proxy.type() != Proxy.Type.DIRECT) return URLStub.validateHost(host)
        val target = route.socketAddress.address ?: throw SecurityException("Plugin Security: '$host' has no address, so it is blocked!")
        URLStub.requirePublic(host, listOf(target))
    }

    /** Opens an address as the plugin's own call would: over the guarded HTTP client, and no files. */
    @JvmStatic
    fun openStream(address: URL): InputStream =
        if (PluginTrust.callerIsTrusted()) address.openStream() else URLStub.openStream(address)

    @JvmStatic
    fun getByName(host: String?): InetAddress =
        if (PluginTrust.callerIsTrusted()) InetAddress.getByName(host) else InetAddressStub.getByName(host)

    private fun require(type: Class<*>, member: String?) {
        if (!ReflectionStub.isReflectionAllowed(type, member)) requireNoPlugin(type, member)
    }

    /** Of what is closed to plugins: trusted ones may have it, and so may the app itself. */
    private fun requireNoPlugin(type: Class<*>, member: String?) {
        if (PluginTrust.callerIsTrusted()) return
        // The app makes its own replies with the same libraries, on threads no plugin is running on.
        if (OWN_PACKAGES.any { type.name.startsWith(it) } && !PluginTrust.isPluginRunning()) return
        val name = if (member == null) type.name else "${type.name}.$member"
        AppLogger.w("Plugin Security: Blocked a library's access to $name")
        throw SecurityException("Plugin Security: '$name' is closed to plugins, also through a library.")
    }

    private const val CONSTRUCTOR = "<init>"
    private val WEB = setOf("http", "https")

    private const val SCRIPT_CONTEXT = "org.mozilla.javascript.Context"

    /** Those that look for a class by a name of their own. Others do it by a name that a script or a plugin gave them. */
    private val SCRIPT_ENGINE = setOf(
        SCRIPT_CONTEXT, "org.mozilla.javascript.ContextFactory", "org.mozilla.javascript.Kit", "org.mozilla.javascript.NativeJavaObject",
        "org.mozilla.javascript.ScriptRuntime", "org.mozilla.javascript.VMBridge", "org.mozilla.classfile.TypeInfo",
    )

    private val STACK = StackWalker.getInstance(StackWalker.Option.RETAIN_CLASS_REFERENCE)
}
