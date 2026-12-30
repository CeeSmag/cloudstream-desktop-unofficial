package com.lagradost.runtime.loader.stubs

import com.lagradost.common.logging.AppLogger
import com.lagradost.runtime.loader.CompatPluginClassLoader
import com.lagradost.runtime.loader.PluginTrust
import com.lagradost.runtime.loader.SafePluginClassLoader
import com.lagradost.runtime.security.CallRewrites
import com.lagradost.runtime.security.FileRules
import com.lagradost.runtime.security.GuardedMemberPolicy
import com.lagradost.runtime.security.KotlinReflectionPolicy
import com.lagradost.runtime.security.PluginSecurityPolicy
import java.lang.reflect.AccessibleObject
import java.lang.reflect.Constructor
import java.lang.reflect.Executable
import java.lang.reflect.Field
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Member
import java.lang.reflect.Method

/**
 * Overlay of the pinned reference [ReflectionStub]: closes reflection bypasses on
 * [GuardedMemberPolicy.GUARDED_CLASS_NAMES] (`URLConnection`/`HttpURLConnection`/
 * `HttpsURLConnection`, `InetAddress`, `Proxy`), `java.net.URLClassLoader`, `javax.net.ssl.SSL*Socket*`,
 * and reflective `URL.openConnection`/`openStream`/`getContent`.
 *
 * [isReflectionAllowed] is the one rule for reflection of either kind: [KotlinReflectionStub] asks it
 * about the Java members behind Kotlin's callables. Kotlin's reflection types themselves are open to
 * reflection as far as they are to a direct call ([KotlinReflectionPolicy.isOpen]).
 */
object ReflectionStub {

    private val EXPLICIT_DENY_PREFIXES = listOf(
        // System and Process
        "java.lang.System",
        "java.lang.Runtime",
        "java.lang.Process",
        "java.lang.ProcessBuilder",
        "java.lang.Thread",
        "java.lang.ThreadGroup",
        "java.lang.ClassLoader",
        "java.lang.SecurityManager",
        "java.lang.Compiler",
        "java.lang.instrument.",
        "java.lang.management.",

        // Meta-Reflection & Invocation
        "java.lang.reflect.",
        "java.lang.invoke.",
        "com.lagradost.runtime.loader.stubs.",
        "com.lagradost.runtime.loader.SafePluginClassLoader",

        // Filesystem and Direct I/O
        "java.io.File",
        "java.io.FileInputStream",
        "java.io.FileOutputStream",
        "java.io.RandomAccessFile",
        "java.nio.file.",
        "java.awt.Desktop",
        "java.awt.Robot",

        // Raw Networking & ClassLoader subclasses in java.net / javax.net.ssl
        "java.net.Socket",
        "java.net.ServerSocket",
        "java.net.DatagramSocket",
        "java.net.NetworkInterface",
        "java.net.InetSocketAddress",
        "java.net.SocketAddress",
        "java.net.URLClassLoader",
        "javax.net.ssl.SSLSocket",
        "javax.net.ssl.SSLServerSocket",

        // Host Desktop Application Internals & Storage
        "com.lagradost.cloudstream3.desktop.",
        "com.lagradost.common.",
        "com.lagradost.runtime.",
        "app.cash.sqldelight.",
        "com.sun.jna.",
        "org.bytedeco.",

        // JDK Internals
        "sun.",
        "com.sun.",
        "jdk.",
        "com.oracle.",
        "javax.script.",
        "javax.naming.",
    )

    private val WHITELIST_EXACT = setOf(
        "java.net.URI",
        "java.net.URL",
        "java.net.URLDecoder",
        "java.net.URLEncoder",
        "java.net.HttpCookie",
        "java.net.IDN",
    )

    private val BLOCKED_URL_MEMBERS = setOf("openConnection", "openStream", "getContent")

    private val WHITELIST_PREFIXES = listOf(
        // Standard Collections & Utilities
        "java.util.",
        "java.text.",
        "java.time.",
        "java.math.",

        // Safe Crypto & TLS context types (SSLSocket* and HttpsURLConnection blocked above)
        "java.security.",
        "javax.crypto.",
        "javax.net.ssl.",

        // Kotlin Runtime & Serialization
        "kotlin.",
        "kotlinx.serialization.",
        "kotlinx.coroutines.",

        // Safe Parsers (HTML / JSON / XML)
        "org.jsoup.",
        "com.fleeksoft.ksoup.",
        "com.fasterxml.jackson.",
        "com.google.gson.",
        "org.json.",
        "org.mozilla.",
        "com.evilsnow.rhino.",
        "org.schabi.newpipe.extractor.",

        // Network Client Library
        "okhttp3.",
        "okio.",
        "io.ktor.",

        // CloudStream Ecosystem Public APIs
        "com.lagradost.cloudstream3.",
        "com.lagradost.nicehttp.",
        "com.lagradost.api.",

        // Android Compatibility Stubs
        "android.",
        "androidx.",
        "com.android.",
        "com.google.android.",
    )

    private val SAFE_JAVA_LANG_CLASSES = setOf(
        "java.lang.Object",
        "java.lang.String",
        "java.lang.CharSequence",
        "java.lang.Number",
        "java.lang.Integer",
        "java.lang.Long",
        "java.lang.Double",
        "java.lang.Float",
        "java.lang.Short",
        "java.lang.Byte",
        "java.lang.Boolean",
        "java.lang.Character",
        "java.lang.Character\$UnicodeScript",
        "java.lang.Void",
        "java.lang.Enum",
        "java.lang.Throwable",
        "java.lang.Exception",
        "java.lang.RuntimeException",
        "java.lang.InterruptedException",
        "java.lang.IllegalArgumentException",
        "java.lang.IllegalStateException",
        "java.lang.NullPointerException",
        "java.lang.IndexOutOfBoundsException",
        "java.lang.StringBuilder",
        "java.lang.StringBuffer",
        "java.lang.Comparable",
        "java.lang.Iterable",
        "java.lang.Cloneable",
        "java.lang.Math",
    )

    /**
     * What the rule says about a whole class: [isClosed] when only trusted plugins may have it, and
     * [byMember] when the answer depends on the member as well.
     */
    private class ClassRule(val isOpen: Boolean, val isClosed: Boolean, val byMember: Boolean)

    /** The answer for a class never changes, and Kotlin's callables ask for the same few again and again. */
    private val classRules = object : ClassValue<ClassRule>() {
        override fun computeValue(type: Class<*>): ClassRule {
            val owner = type.name.replace('.', '/')
            val byMember = type.name == "java.net.URL" || CallRewrites.isOwner(owner) || KotlinReflectionPolicy.isGuardedOwner(owner)
            return ClassRule(isOpenClass(type), isClosedClass(type), byMember)
        }
    }

    fun isReflectionAllowed(targetClass: Class<*>, memberName: String? = null): Boolean {
        val rootClass = rootOf(targetClass)
        val rule = classRules.get(rootClass)
        return rule.isOpen && (!rule.isClosed || PluginTrust.callerIsTrusted()) &&
            (!rule.byMember || isOpenMember(rootClass.name, memberName))
    }

    /**
     * The same for a member itself, private ones included. Closed as well is one of the program that is
     * handed a file, which a call of the plugin's own has checked first, and one with a type a call could
     * not name ([hasClosedType]).
     */
    fun isReflectionAllowed(member: Member): Boolean {
        val name = if (member is Constructor<*>) "<init>" else member.name
        if (!isReflectionAllowed(member.declaringClass, name)) return false
        return isOwnClass(member.declaringClass) || !(hasClosedType(member) || FileRules.isHandedAFile(member)) || PluginTrust.callerIsTrusted()
    }

    /**
     * Whether a member takes, gives or keeps something closed to plugins, such as a class loader, a socket
     * or a file system, or is handed a method or field: libraries have private helpers that call whatever
     * they are given. The verifier judges a plugin's own calls (`CallTargets.handlesClosedType`).
     */
    private fun hasClosedType(member: Member): Boolean = when (member) {
        is Field -> isClosedType(member.type) || isMemberType(member.type)
        is Executable -> member is Method && isClosedType(member.returnType) ||
            member.parameterCount > 0 && member.parameterTypes.any { isClosedType(it) || isMemberType(it) }
        else -> false
    }

    private fun isClosedType(type: Class<*>) = !type.isPrimitive && classRules.get(rootOf(type)).isClosed

    private fun isMemberType(type: Class<*>) = rootOf(type).let { AccessibleObject::class.java.isAssignableFrom(it) || it == Member::class.java }

    private tailrec fun rootOf(type: Class<*>): Class<*> = if (type.isArray) rootOf(type.componentType) else type

    /** What a plugin may not name it may not reflect on either; its own classes are its own affair. */
    private fun isClosedClass(rootClass: Class<*>): Boolean =
        !rootClass.isPrimitive && rootClass.classLoader !is CompatPluginClassLoader && !PluginSecurityPolicy.isClassAllowed(rootClass.name)

    private fun isOpenClass(rootClass: Class<*>): Boolean {
        if (rootClass.isPrimitive) return true
        val className = rootClass.name

        // 1. Explicit Deny & member-guarded JDK types (must stay out of reflection).
        if (className in GuardedMemberPolicy.GUARDED_CLASS_NAMES || EXPLICIT_DENY_PREFIXES.any { className.startsWith(it) }) {
            return false
        }

        // 2. Allow any class loaded by the plugin's own ClassLoader (plugin internal code)
        val loader = rootClass.classLoader
        if (loader is CompatPluginClassLoader || loader is SafePluginClassLoader) {
            return true
        }

        // 3. Safe java.lang and exact java.net value types, then whitelisted prefixes (Collections,
        // JSON libraries, CloudStream models, OkHttp). Anything else is denied by default.
        return className in SAFE_JAVA_LANG_CLASSES || className in WHITELIST_EXACT || WHITELIST_PREFIXES.any { className.startsWith(it) }
    }

    private fun isOpenMember(className: String, memberName: String?): Boolean {
        if (className == "java.net.URL" && memberName in BLOCKED_URL_MEMBERS) return false
        val owner = className.replace('.', '/')
        val isClosed = memberName != null && (
            CallRewrites.isReplaced(owner, memberName) ||
                (KotlinReflectionPolicy.isGuardedOwner(owner) && !KotlinReflectionPolicy.isOpen(owner, memberName))
            )
        // Trusted plugins may do with these by reflection what they like.
        return !isClosed || PluginTrust.callerIsTrusted()
    }

    @JvmStatic
    fun invoke(method: Method, obj: Any?, args: Array<Any?>?): Any? {
        requireAllowed(method, "invoke")
        return method.invoke(obj, *(args ?: emptyArray()))
    }

    @JvmStatic
    fun get(field: Field, obj: Any?): Any? {
        requireAllowed(field, "get")
        return field.get(obj)
    }

    @JvmStatic
    fun getBoolean(field: Field, obj: Any?): Boolean = primitive(field).getBoolean(obj)

    @JvmStatic
    fun getByte(field: Field, obj: Any?): Byte = primitive(field).getByte(obj)

    @JvmStatic
    fun getChar(field: Field, obj: Any?): Char = primitive(field).getChar(obj)

    @JvmStatic
    fun getShort(field: Field, obj: Any?): Short = primitive(field).getShort(obj)

    @JvmStatic
    fun getInt(field: Field, obj: Any?): Int = primitive(field).getInt(obj)

    @JvmStatic
    fun getLong(field: Field, obj: Any?): Long = primitive(field).getLong(obj)

    @JvmStatic
    fun getFloat(field: Field, obj: Any?): Float = primitive(field).getFloat(obj)

    @JvmStatic
    fun getDouble(field: Field, obj: Any?): Double = primitive(field).getDouble(obj)

    @JvmStatic
    fun set(field: Field, obj: Any?, value: Any?) {
        requireAllowed(field, "set")
        field.set(obj, value)
    }

    @JvmStatic
    fun setBoolean(field: Field, obj: Any?, value: Boolean) = primitive(field).setBoolean(obj, value)

    @JvmStatic
    fun setByte(field: Field, obj: Any?, value: Byte) = primitive(field).setByte(obj, value)

    @JvmStatic
    fun setChar(field: Field, obj: Any?, value: Char) = primitive(field).setChar(obj, value)

    @JvmStatic
    fun setShort(field: Field, obj: Any?, value: Short) = primitive(field).setShort(obj, value)

    @JvmStatic
    fun setInt(field: Field, obj: Any?, value: Int) = primitive(field).setInt(obj, value)

    @JvmStatic
    fun setLong(field: Field, obj: Any?, value: Long) = primitive(field).setLong(obj, value)

    @JvmStatic
    fun setFloat(field: Field, obj: Any?, value: Float) = primitive(field).setFloat(obj, value)

    @JvmStatic
    fun setDouble(field: Field, obj: Any?, value: Double) = primitive(field).setDouble(obj, value)

    private fun primitive(field: Field): Field {
        requireAllowed(field, "field access", unlessTrusted = true)
        // The JVM would judge this class as the caller, not the plugin's, whose own fields are at stake.
        if (isOwnClass(field.declaringClass)) field.trySetAccessible()
        return field
    }

    private fun isOwnClass(target: Class<*>) = target.classLoader is CompatPluginClassLoader

    @JvmStatic
    fun newInstance(constructor: Constructor<*>, args: Array<Any?>?): Any {
        requireAllowed(constructor, "newInstance")
        return constructor.newInstance(*(args ?: emptyArray()))
    }

    /** `Class.newInstance()`, which Android code still uses. */
    @JvmStatic
    fun newInstance(target: Class<*>): Any {
        if (!isReflectionAllowed(target, "<init>") && !PluginTrust.callerIsTrusted()) refuse(target, "<init>", "newInstance")
        @Suppress("DEPRECATION")
        return if (isOwnClass(target)) newOwnInstance(target) else target.newInstance()
    }

    /** A plugin may make its own classes that nobody else sees; the errors are those of [Class.newInstance]. */
    private fun newOwnInstance(target: Class<*>): Any = try {
        target.getDeclaredConstructor().apply { trySetAccessible() }.newInstance()
    } catch (missing: NoSuchMethodException) {
        throw InstantiationException(target.name).initCause(missing)
    } catch (failure: InvocationTargetException) {
        throw failure.targetException
    }

    @JvmStatic
    fun setAccessible(accessibleObject: AccessibleObject, flag: Boolean) {
        requireOpenable(accessibleObject)
        accessibleObject.isAccessible = flag
    }

    @JvmStatic
    fun setAccessible(accessibleObjects: Array<AccessibleObject>, flag: Boolean) {
        // The library's own copy is judged and opened, so that the array cannot change in between.
        val judged = accessibleObjects.copyOf()
        judged.forEach { requireOpenable(it, unlessTrusted = true) }
        AccessibleObject.setAccessible(judged, flag)
    }

    @JvmStatic
    fun trySetAccessible(accessibleObject: AccessibleObject): Boolean {
        requireOpenable(accessibleObject, unlessTrusted = true)
        return accessibleObject.trySetAccessible()
    }

    private fun requireOpenable(accessibleObject: AccessibleObject, unlessTrusted: Boolean = false) {
        if (accessibleObject is Member) requireAllowed(accessibleObject, "setAccessible", unlessTrusted)
    }

    /** [unlessTrusted]: trusted plugins always had this one unguarded; the others hold for them too. */
    private fun requireAllowed(member: Member, action: String, unlessTrusted: Boolean = false) {
        if (isReflectionAllowed(member) || (unlessTrusted && PluginTrust.callerIsTrusted())) return
        refuse(member.declaringClass, if (member is Constructor<*>) "<init>" else member.name, action)
    }

    private fun refuse(declaringClass: Class<*>, memberName: String, action: String): Nothing {
        AppLogger.w("Plugin Security: Blocked reflection $action on ${declaringClass.name}.$memberName")
        throw SecurityException(
            "Plugin Security: Reflection $action on ${declaringClass.name}.$memberName is blocked by Default Deny policy.",
        )
    }
}
