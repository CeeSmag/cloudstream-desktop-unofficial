package com.lagradost.runtime.security

import com.lagradost.runtime.loader.PluginBytecodeTransformer
import com.lagradost.runtime.loader.PluginTrust
import com.lagradost.runtime.loader.SafePluginClassLoader
import com.lagradost.runtime.loader.stubs.ReflectionStub
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.testsupport.GuardedWorld
import com.lagradost.runtime.testsupport.OpenJdk
import com.lagradost.runtime.testsupport.SyntheticClass
import com.lagradost.runtime.testsupport.SyntheticJar
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import org.objectweb.asm.tree.MethodInsnNode
import java.io.File
import java.lang.reflect.Modifier
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** What the JDK does by name for whoever asks: made from the JDK itself, so a newer one with something new fails here. */
class JdkSurfaceTest {

    @TempDir
    lateinit var tempDir: File

    @Test
    fun `no class loader is open to plugins`() {
        val loaders = OpenJdk.classes.filter { type -> generateSequence(load(type.name)) { it.superclass }.any { it == ClassLoader::class.java } }
        assertEquals(emptyList(), loaders.map { it.name })
    }

    @Test
    fun `every open type that makes or calls something by name is reviewed`() {
        val found = OpenJdk.classes.filter { type -> type.methods.any { method -> method.instructions.any { it is MethodInsnNode && isByName(it) } } }
            .map { it.name.replace('/', '.') }.filterNot { it in PER_SYSTEM }.toSortedSet()

        assertEquals(emptyList(), found.filter { name -> REVIEWED.keys.none { name == it || name.startsWith("$it\$") } })
        assertEquals(emptyList(), REVIEWED.keys.filter { reviewed -> found.none { it == reviewed || it.startsWith("$reviewed\$") } }, "no longer there")
    }

    /** By their names, inherited ones included: the JDK has no other mark for what changes it for everybody. */
    @Test
    fun `every open member that changes something for the whole process has a stand-in or a review`() {
        val changing = OpenJdk.classes.filter { it.access and Opcodes.ACC_PUBLIC != 0 }.flatMap { load(it.name).methods.toList() }
            .filter { Modifier.isStatic(it.modifiers) && CHANGES.containsMatchIn(it.name) }
        val left = changing.filterNot { method ->
            val ref = MemberRef(Type.getInternalName(method.declaringClass), method.name, Type.getMethodDescriptor(method))
            CallRewrites.redirectFor(ref) != null || GuardedMemberPolicy.isGuardedOwner(ref.owner)
        }

        assertTrue(changing.size > 40, "only ${changing.size}")
        assertEquals(REVIEWED_CHANGES.keys.toSortedSet(), left.map { "${it.declaringClass.name}.${it.name}" }.toSortedSet())
    }

    private fun isByName(call: MethodInsnNode): Boolean = when (call.owner) {
        "java/lang/Class" -> call.name == "forName" || call.name == "newInstance"
        "java/lang/ClassLoader", "java/security/SecureClassLoader" -> call.name == "loadClass" || call.name == "defineClass"
        "java/lang/reflect/Constructor" -> call.name == "newInstance"
        "java/lang/reflect/Method" -> call.name == "invoke"
        "java/util/ServiceLoader" -> call.name.startsWith("load")
        "java/lang/ProcessBuilder" -> call.name == "start"
        "java/lang/System", "java/lang/Runtime" -> call.name == "load" || call.name == "loadLibrary" || call.name == "exec"
        else -> false
    }

    @Test
    fun `the closed types of the JDK are closed by name and to reflection`() {
        val closed = listOf(
            "java.security.SecureClassLoader", "java.util.spi.ToolProvider", "java.util.logging.FileHandler", "java.util.logging.SocketHandler",
            "java.util.logging.MemoryHandler", "java.util.logging.LogManager", "java.security.DomainLoadStoreParameter", "java.security.URIParameter",
            "java.security.Policy", "java.security.cert.LDAPCertStoreParameters",
        )
        for (name in closed) {
            val user = SyntheticClass("com/example/byname/User").method("use", "()V") {
                visitMethodInsn(Opcodes.INVOKESTATIC, name.replace('.', '/'), "any", "()V", false)
                visitInsn(Opcodes.RETURN)
            }
            val jar = SyntheticJar.write(tempDir, "user", user).also { PluginBytecodeTransformer.transform(it) }
            assertTrue(PluginSecurityVerifier.collectFindings(jar, "probe-plugin").violations.any { name in it }, name)
            assertFailsWith<SecurityException>(name) { SafePluginClassLoader(javaClass.classLoader).loadClass(name) }
            assertFalse(PluginSecurityPolicy.isClassAllowed(name), name)
            assertTrue(PluginSecurityPolicy.isClassAllowed(name, isTrusted = true), "unchanged for trusted: $name")
        }
    }

    @Test
    fun `nothing is made by name or reached by reflection past the stand-ins`() {
        val world = GuardedWorld.shared
        assertTrue(world.plugins("names", tempDir, REFUSED, "RefusedByName").size >= 10)

        assertEquals(emptyList(), world.plugins("waysLeftOpen", tempDir, REFUSED, "RefusedByName"))
        assertEquals(emptyList(), world.plugins("waysLeftOpenUntransformed", tempDir, REFUSED, "RefusedByName"))
        assertEquals(emptyList(), world.plugins("closedToTrusted", tempDir, REFUSED, "RefusedByName"))
    }

    @Test
    fun `ordinary use of the JDK's security works`() {
        val world = GuardedWorld.shared
        assertTrue(world.plugins("names", tempDir, ORDINARY, "OrdinarySecurity").size >= 9)

        assertEquals(emptyList(), world.plugins("failures", tempDir, ORDINARY, "OrdinarySecurity"))
        assertNull(System.getProperty("made.up.setting"))
    }

    /** Every member with a stand-in, so that a line added to the table later is closed to reflection as well. */
    @Test
    fun `reflection does not reach a member that has a stand-in`() {
        PluginTrust.noteUntrustedPlugin()
        for (ref in CallRewrites.all().keys) {
            assertFalse(ReflectionStub.isReflectionAllowed(load(ref.owner), ref.name), "$ref")
        }
    }

    private fun load(internalName: String): Class<*> = Class.forName(internalName.replace('/', '.'), false, javaClass.classLoader)

    private companion object {
        const val REFUSED = "com.example.byname.refused"
        const val ORDINARY = "com.example.byname.ordinary"

        val CHANGES = Regex("^(set|add|remove|register|unregister|install|insert|clear|reset|refresh|configure)")

        private const val ITS_ARGUMENT = "changes only what it is given"

        val REVIEWED_CHANGES = mapOf(
            "java.lang.Math.addExact" to "a sum",
            "java.lang.StrictMath.addExact" to "a sum",
            "java.lang.Thread.setDefaultUncaughtExceptionHandler" to "`ThreadStub`, which plugins have in its place, leaves it out",
            "java.lang.reflect.Array.set" to ITS_ARGUMENT,
            "java.lang.reflect.Array.setBoolean" to ITS_ARGUMENT,
            "java.lang.reflect.Array.setByte" to ITS_ARGUMENT,
            "java.lang.reflect.Array.setChar" to ITS_ARGUMENT,
            "java.lang.reflect.Array.setDouble" to ITS_ARGUMENT,
            "java.lang.reflect.Array.setFloat" to ITS_ARGUMENT,
            "java.lang.reflect.Array.setInt" to ITS_ARGUMENT,
            "java.lang.reflect.Array.setLong" to ITS_ARGUMENT,
            "java.lang.reflect.Array.setShort" to ITS_ARGUMENT,
            "java.net.CookieHandler.setDefault" to "its class, which a call has to name, is closed",
            "java.time.zone.ZoneRulesProvider.refresh" to "reads the JDK's own rules again",
            "java.time.zone.ZoneRulesProvider.registerProvider" to "adds zones; a name that is there is refused",
            "java.util.Arrays.setAll" to ITS_ARGUMENT,
            "java.util.Collections.addAll" to ITS_ARGUMENT,
            "java.util.ResourceBundle.clearCache" to "read again when needed",
            "java.util.concurrent.locks.LockSupport.setCurrentBlocker" to "a note on the thread that calls",
        )

        /** Not on every system: they load the library of the JDK they need. */
        val PER_SYSTEM = setOf("java.util.prefs.WindowsPreferences", "java.util.prefs.FileSystemPreferences", "java.util.prefs.MacOSXPreferencesFile")

        private const val JDK_CHOICE = "the JDK's own choice, or a system property, which plugins cannot set"
        private const val RIGHT_TYPE = "makes only classes of the type it is for"

        val REVIEWED = mapOf(
            "java.lang.Class" to "the plugin's own `forName` goes through its class loader; the rest has its own table",
            "java.lang.Runtime" to "goes to a stand-in",
            "java.lang.System" to "goes to a stand-in; the rest is the JDK's start",
            "java.net.InetAddress" to JDK_CHOICE,
            "java.net.URL" to "$JDK_CHOICE; handlers of its own need a closed type",
            "java.net.URLConnection" to JDK_CHOICE,
            "java.nio.charset.Charset" to RIGHT_TYPE,
            "java.security.IdentityScope" to JDK_CHOICE,
            "java.security.Provider" to "`newInstance` and `configure` go to a stand-in",
            "java.security.Security" to "looks the interface of a service up, no more",
            "java.security.UnresolvedPermission" to RIGHT_TYPE,
            "java.time.chrono.AbstractChronology" to RIGHT_TYPE,
            "java.time.zone.ZoneRulesProvider" to JDK_CHOICE,
            "java.util.ResourceBundle" to RIGHT_TYPE,
            "java.util.ServiceLoader" to "$RIGHT_TYPE, as the files of the program name them, or the plugin's own class loader",
            "java.util.concurrent.ForkJoinPool" to JDK_CHOICE,
            "java.util.concurrent.ForkJoinTask" to "copies an exception of the task",
            "java.util.prefs.Preferences" to JDK_CHOICE,
            "java.util.random.RandomGeneratorFactory" to RIGHT_TYPE,
            "java.util.spi.AbstractResourceBundleProvider" to RIGHT_TYPE,
            "javax.crypto.CryptoPolicyParser" to JDK_CHOICE,
            "javax.crypto.extObjectInputStream" to "of `SealedObject`, which is closed",
            "javax.net.ssl.SSLServerSocketFactory" to JDK_CHOICE,
            "javax.net.ssl.SSLSocketFactory" to JDK_CHOICE,
        )
    }
}
