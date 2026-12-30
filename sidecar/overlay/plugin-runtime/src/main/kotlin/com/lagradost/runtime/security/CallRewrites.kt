package com.lagradost.runtime.security

import com.lagradost.runtime.loader.stubs.ExecutorsStub
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule.Redirect

/**
 * Calls of types that are open to plugins, of which only these members go to a stand-in: programs,
 * native libraries and the end of the process, facts about the PC, settings of the whole program
 * (properties, security providers, defaults, streams, loggers), objects made by name, unguarded HTTP, thread pools and files ([FileRules]).
 *
 * This and the tables of [GuardedMemberPolicy] are the only places where a one-to-one replacement is
 * written down. `PluginCallRewriter` applies them to calls and `HandleBridges` to method handles, so
 * a line added here holds for both. Stateless and immutable: safe to use from any thread.
 */
object CallRewrites {

    private const val STUBS = "com/lagradost/runtime/loader/stubs/"
    private const val STRING = "Ljava/lang/String;"
    private const val RUNTIME = "java/lang/Runtime"
    private const val SYSTEM = "java/lang/System"
    private const val URL = "java/net/URL"
    private const val CLIENT_BUILDER = "okhttp3/OkHttpClient\$Builder"
    private const val PRIVACY = "com/lagradost/cloudstream3/PrivacySpoofer"

    private val REDIRECTS: Map<MemberRef, Redirect> = LinkedHashMap<MemberRef, Redirect>().apply {
        runtime()
        system()
        onInstance(URL, "openConnection", "()Ljava/net/URLConnection;", STUBS + "URLStub")
        onInstance(URL, "openConnection", "(Ljava/net/Proxy;)Ljava/net/URLConnection;", STUBS + "URLStub")
        onInstance(URL, "openStream", "()Ljava/io/InputStream;", STUBS + "URLStub")
        onInstance(URL, "getContent", "()Ljava/lang/Object;", STUBS + "URLStub")
        onInstance(URL, "getContent", "([Ljava/lang/Class;)Ljava/lang/Object;", STUBS + "URLStub")
        onInstance(CLIENT_BUILDER, "build", "()Lokhttp3/OkHttpClient;", STUBS + "URLStub", "buildSafeOkHttpClient")
        onClass("java/util/Locale", "getDefault", "()Ljava/util/Locale;", PRIVACY, "getSpoofedLocale")
        onClass("java/util/TimeZone", "getDefault", "()Ljava/util/TimeZone;", PRIVACY, "getSpoofedTimeZone")
        onClass("java/time/ZoneId", "systemDefault", "()Ljava/time/ZoneId;", PRIVACY, "getSpoofedZoneId")
        onInstance("java/security/Provider\$Service", "newInstance", "(Ljava/lang/Object;)Ljava/lang/Object;", STUBS + "ProviderStub")
        onInstance("java/security/Provider", "configure", "($STRING)Ljava/security/Provider;", STUBS + "ProviderStub")
        processSettings()
        loggers()
        classesByName()
        for (method in ExecutorsStub.INTERCEPTED_METHODS) {
            onClass("java/util/concurrent/Executors", method.substringBefore(':'), method.substringAfter(':'), STUBS + "ExecutorsStub")
        }
        putAll(FileRules.redirects())
    }

    /** What takes the place of a call of [ref], or `null` when it stays as it is. */
    fun redirectFor(ref: MemberRef): Redirect? = REDIRECTS[ref]

    private val NAMES: Map<String, Set<String>> = REDIRECTS.keys.groupBy({ it.owner }, { it.name }).mapValues { it.value.toSet() }

    /** Whether a member of this class goes to a stand-in; an [owner] is `java/util/Locale`. */
    fun isOwner(owner: String): Boolean = owner in NAMES

    /** Whether a member of that name does. Reflection knows no stand-ins, so there it is closed. */
    fun isReplaced(owner: String, name: String): Boolean = NAMES[owner]?.contains(name) == true

    /** Every replaced member, for drift tests and diagnostics. */
    fun all(): Map<MemberRef, Redirect> = REDIRECTS

    private fun MutableMap<MemberRef, Redirect>.runtime() {
        val stub = STUBS + "RuntimeStub"
        for (command in listOf(STRING, "[$STRING")) for (rest in listOf("", "[$STRING", "[${STRING}Ljava/io/File;")) {
            onInstance(RUNTIME, "exec", "($command$rest)Ljava/lang/Process;", stub)
        }
        for (name in listOf("load", "loadLibrary")) onInstance(RUNTIME, name, "($STRING)V", stub)
        for (name in listOf("exit", "halt")) onInstance(RUNTIME, name, "(I)V", stub)
        for (name in listOf("maxMemory", "totalMemory", "freeMemory")) onInstance(RUNTIME, name, "()J", stub)
        onInstance(RUNTIME, "availableProcessors", "()I", stub)
    }

    private fun MutableMap<MemberRef, Redirect>.system() {
        val stub = STUBS + "SystemStub"
        onClass(SYSTEM, "exit", "(I)V", stub)
        for (name in listOf("load", "loadLibrary")) onClass(SYSTEM, name, "($STRING)V", stub)
        onClass(SYSTEM, "setSecurityManager", "(Ljava/lang/SecurityManager;)V", stub)
        onClass(SYSTEM, "getProperty", "($STRING)$STRING", stub)
        onClass(SYSTEM, "getProperty", "($STRING$STRING)$STRING", stub)
        onClass(SYSTEM, "getProperties", "()Ljava/util/Properties;", stub)
        onClass(SYSTEM, "getenv", "($STRING)$STRING", stub)
        onClass(SYSTEM, "getenv", "()Ljava/util/Map;", stub)
        val settings = STUBS + "SystemPropertyStub"
        onClass(SYSTEM, "setProperty", "($STRING$STRING)$STRING", settings)
        onClass(SYSTEM, "clearProperty", "($STRING)$STRING", settings)
        onClass(SYSTEM, "setProperties", "(Ljava/util/Properties;)V", settings)
        onClass("java/security/Security", "setProperty", "($STRING$STRING)V", settings, "setSecurityProperty")
    }

    private fun MutableMap<MemberRef, Redirect>.processSettings() {
        val stub = STUBS + "ProcessSettingsStub"
        onClass("java/security/Security", "insertProviderAt", "(Ljava/security/Provider;I)I", stub)
        onClass("java/security/Security", "addProvider", "(Ljava/security/Provider;)I", stub)
        onClass("java/security/Security", "removeProvider", "($STRING)V", stub)
        onClass("javax/net/ssl/SSLContext", "setDefault", "(Ljavax/net/ssl/SSLContext;)V", stub)
        onClass("java/util/Locale", "setDefault", "(Ljava/util/Locale;)V", stub)
        onClass("java/util/Locale", "setDefault", "(Ljava/util/Locale\$Category;Ljava/util/Locale;)V", stub)
        onClass("java/util/TimeZone", "setDefault", "(Ljava/util/TimeZone;)V", stub)
        onClass(URL, "setURLStreamHandlerFactory", "(Ljava/net/URLStreamHandlerFactory;)V", stub)
        onClass(SYSTEM, "setIn", "(Ljava/io/InputStream;)V", stub)
        for (name in listOf("setOut", "setErr")) onClass(SYSTEM, name, "(Ljava/io/PrintStream;)V", stub)
    }

    /** Kotlin's own check whether a class is there also starts it, whatever its name. */
    private fun MutableMap<MemberRef, Redirect>.classesByName() {
        for (rest in listOf("", STRING)) onClass("kotlin/jvm/internal/Intrinsics", "checkHasClass", "($STRING$rest)V", STUBS + "ClassSearchStub")
    }

    private fun MutableMap<MemberRef, Redirect>.loggers() {
        val changes = listOf(
            "addHandler(Ljava/util/logging/Handler;)V", "removeHandler(Ljava/util/logging/Handler;)V", "getHandlers()[Ljava/util/logging/Handler;",
            "setLevel(Ljava/util/logging/Level;)V", "setFilter(Ljava/util/logging/Filter;)V", "setUseParentHandlers(Z)V",
            "setParent(Ljava/util/logging/Logger;)V", "setResourceBundle(Ljava/util/ResourceBundle;)V",
        )
        for (member in changes) onInstance("java/util/logging/Logger", member.substringBefore('('), "(" + member.substringAfter('('), STUBS + "ProcessSettingsStub")
    }

    /** The stand-in takes the receiver first. */
    private fun MutableMap<MemberRef, Redirect>.onInstance(owner: String, name: String, descriptor: String, stub: String, standIn: String = name) {
        put(MemberRef(owner, name, descriptor), Redirect(stub, standIn, descriptor.replaceFirst("(", "(L$owner;"), instance = true))
    }

    private fun MutableMap<MemberRef, Redirect>.onClass(owner: String, name: String, descriptor: String, stub: String, standIn: String = name) {
        put(MemberRef(owner, name, descriptor), Redirect(stub, standIn, descriptor, instance = false))
    }
}
