package com.lagradost.runtime.library

import com.lagradost.runtime.loader.PluginBytecodeTransformer
import com.lagradost.runtime.loader.SafePluginClassLoader
import com.lagradost.runtime.security.PluginSecurityVerifier
import com.lagradost.runtime.testsupport.GuardedWorld
import com.lagradost.runtime.testsupport.SyntheticClass
import com.lagradost.runtime.testsupport.SyntheticJar
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.Opcodes
import java.io.File
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

/** Scripts of a plugin reach what the plugin itself may reach, and run as they always did. */
class ScriptGuardTest {

    @TempDir
    lateinit var tempDir: File

    @Test
    fun `no script reaches what is closed to the plugin`() {
        assertTrue(world.plugins("names", tempDir, REFUSED, "RefusedScripts").size >= 20)

        assertEquals(emptyList(), world.plugins("waysLeftOpen", tempDir, REFUSED, "RefusedScripts"))
        assertEquals(emptyList(), world.plugins("waysLeftOpenUntransformed", tempDir, REFUSED, "RefusedScripts"))
    }

    @Test
    fun `each of these ways works for a trusted plugin`() =
        assertEquals(emptyList(), world.plugins("closedToTrusted", tempDir, REFUSED, "RefusedScripts"))

    @Test
    fun `ordinary scripts run`() {
        assertTrue(world.plugins("names", tempDir, ORDINARY, "OrdinaryScripts").size >= 20)

        assertEquals(emptyList(), world.plugins("failures", tempDir, ORDINARY, "OrdinaryScripts"))
        assertEquals(emptyList(), world.plugins("failuresWhenTrusted", tempDir, ORDINARY, "OrdinaryScripts"))
    }

    /** The guard hides a proxy's members each time a script function is called back; that may not fill the log. */
    @Test
    fun `a function called often is noted once`() {
        val noted = world.plugins("blockedDuring", tempDir, ORDINARY, "OrdinaryScripts", "scriptFunctionCalledOften")

        assertTrue(noted.size <= 2, "${noted.size}: ${noted.take(3)}")
    }

    /** The extractor library runs the video site's own functions on threads of the app. */
    @Test
    fun `the extractor library runs its scripts`() {
        val scripts = world.loader.loadClass("org.schabi.newpipe.extractor.utils.JavaScript")
        val code = "var decode = function (text) { return text.split('').reverse().join('') };"

        val decoded = scripts.getMethod("run", String::class.java, String::class.java, Array<String>::class.java).invoke(null, code, "decode", arrayOf("cba"))

        assertEquals("abc", decoded)
    }

    @Test
    fun `trusted and untrusted plugins run scripts at the same time`() =
        assertEquals(emptyList(), world.plugins("askedTogether", tempDir, REFUSED, "RefusedScripts", "byName").take(3))

    /** They define classes from bytes or read objects from them, so a plugin may not even name them. */
    @Test
    fun `the classes that define classes are closed by name`() {
        val closed = listOf(
            "DefiningClassLoader", "GeneratedClassLoader", "JavaAdapter", "PolicySecurityController", "SecureCaller",
            "optimizer/Codegen", "serialize/ScriptableInputStream", "commonjs/module/Require",
        ).map { "org/mozilla/javascript/$it" }
        for (name in closed) {
            Class.forName(name.replace('/', '.'), false, javaClass.classLoader)
            val user = SyntheticClass("com/example/scripts/User").method("use", "()V") {
                visitMethodInsn(Opcodes.INVOKESTATIC, name, "any", "()V", false)
                visitInsn(Opcodes.RETURN)
            }
            val jar = SyntheticJar.write(tempDir, "user", user).also { PluginBytecodeTransformer.transform(it) }
            assertTrue(PluginSecurityVerifier.collectFindings(jar, "probe-plugin").violations.any { name.replace('/', '.') in it }, name)
            assertFailsWith<ClassNotFoundException>(name) { SafePluginClassLoader(javaClass.classLoader).loadClass(name.replace('/', '.')) }
            SafePluginClassLoader(javaClass.classLoader, isTrusted = true).loadClass(name.replace('/', '.'))
        }
    }

    private companion object {
        const val REFUSED = "com.example.scripts.refused"
        const val ORDINARY = "com.example.scripts.ordinary"
        val world get() = GuardedWorld.shared
    }
}
