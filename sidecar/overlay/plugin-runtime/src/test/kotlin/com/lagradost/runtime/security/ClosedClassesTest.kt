package com.lagradost.runtime.security

import com.lagradost.runtime.loader.CompatPluginClassLoader
import com.lagradost.runtime.loader.SafePluginClassLoader
import com.lagradost.runtime.testsupport.SyntheticClass
import com.lagradost.runtime.testsupport.SyntheticJar
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.Handle
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import java.io.File
import java.lang.reflect.InvocationTargetException
import kotlin.test.assertContains
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** A closed class cannot be passed from one library member to another either, which needs no name of it. */
class ClosedClassesTest {

    @TempDir
    lateinit var tempDir: File

    @Test
    fun `they are found among the types of a descriptor`() {
        for (named in listOf("()Lokio/FileSystem;", "(ILokio/Path;[Lokio/ZipFileSystem;)V", "Lokio/FileSystem;", "(Ljava/lang/Object;)Lokio/FileSystem\$Companion;")) {
            assertTrue(ClosedClasses.isNamedIn(named), named)
        }
        for (open in listOf("()V", "(JI[Ljava/lang/String;)Lokio/Path;", "Lmade/up/okio/FileSystem;", "I", "(LLokio;)V", "L")) {
            assertFalse(ClosedClasses.isNamedIn(open), open)
        }
    }

    /** The file system of the whole PC, by way of a library's getter, handed on to a helper that empties folders. */
    @Test
    fun `a plugin that passes one on is refused by the verifier and by the loader`() {
        for (way in listOf(taking, giving, keeping, inheriting, referring)) {
            val jar = SyntheticJar.write(tempDir, "plugin", way)

            val refused = assertFailsWith<PluginSecurityBlockedException> { PluginSecurityVerifier.verifyJar(jar, "made-up") }
            assertEquals(1, refused.violations.size, "${refused.violations}")
            assertContains(refused.violations.single(), "Disallowed")
            val failure = assertFailsWith<InvocationTargetException>(way.internalName) { run(jar, way.internalName) }.targetException
            assertTrue(generateSequence(failure) { it.cause }.any { it is SecurityException && "may not be used this way" in it.message.orEmpty() }, "$failure")
        }
    }

    /** A plugin may name its own types as it likes, and bring a copy of a library, which is never loaded. */
    @Test
    fun `what is the plugin's own is let through`() {
        val own = SyntheticClass("com/example/Own")
            .method("system", "()Lokio/FileSystem;") { visitInsn(Opcodes.ACONST_NULL); visitInsn(Opcodes.ARETURN) }
        val user = SyntheticClass("com/example/User").method("run", "()V") {
            visitMethodInsn(Opcodes.INVOKESTATIC, "com/example/Own", "system", "()Lokio/FileSystem;", false)
            visitInsn(Opcodes.POP)
            visitInsn(Opcodes.RETURN)
        }
        val copy = SyntheticClass("okhttp3/Cache").method("run", "()V") { listing(this); visitInsn(Opcodes.RETURN) }
        val jar = SyntheticJar.write(tempDir, "own", own, user, copy)

        PluginSecurityVerifier.verifyJar(jar, "made-up")
        run(jar, "com/example/User")
    }

    private fun run(jar: File, className: String) {
        val parent = SafePluginClassLoader(javaClass.classLoader)
        CompatPluginClassLoader(arrayOf(jar.toURI().toURL()), parent).use { loader ->
            // Something of the plugin starts first, and then what is refused, in a class of its own.
            Starter.start(loader, className.replace('/', '.'))
        }
    }

    private object Starter {
        fun start(loader: ClassLoader, name: String) = try {
            loader.loadClass(name).getMethod("run").invoke(null)
        } catch (refused: SecurityException) {
            throw InvocationTargetException(refused)
        }
    }

    private companion object {
        const val SYSTEM = "Lokio/FileSystem;"
        const val HELPERS = "okhttp3/internal/_UtilCommonKt"
        const val SUFFIXES = "okhttp3/internal/publicsuffix/ResourcePublicSuffixList"

        fun listing(code: MethodVisitor) = with(code) {
            visitInsn(Opcodes.ACONST_NULL)
            visitInsn(Opcodes.ACONST_NULL)
            visitMethodInsn(Opcodes.INVOKESTATIC, HELPERS, "deleteContents", "(${SYSTEM}Lokio/Path;)V", false)
        }

        val taking = SyntheticClass("com/example/Taking").method("run", "()V") { listing(this); visitInsn(Opcodes.RETURN) }
        val giving = SyntheticClass("com/example/Giving").method("run", "()V") {
            visitInsn(Opcodes.ACONST_NULL)
            visitTypeInsn(Opcodes.CHECKCAST, SUFFIXES)
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, SUFFIXES, "getFileSystem", "()$SYSTEM", false)
            visitInsn(Opcodes.POP)
            visitInsn(Opcodes.RETURN)
        }
        val keeping = SyntheticClass("com/example/Keeping").method("run", "()V") {
            visitFieldInsn(Opcodes.GETSTATIC, SUFFIXES, "made", SYSTEM)
            visitInsn(Opcodes.POP)
            visitInsn(Opcodes.RETURN)
        }
        val inheriting = SyntheticClass("com/example/Inheriting", SUFFIXES).method("run", "()V") {
            visitInsn(Opcodes.ACONST_NULL)
            visitTypeInsn(Opcodes.CHECKCAST, "com/example/Inheriting")
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, "com/example/Inheriting", "getFileSystem", "()$SYSTEM", false)
            visitInsn(Opcodes.POP)
            visitInsn(Opcodes.RETURN)
        }
        val referring = SyntheticClass("com/example/Referring").method("run", "()V") {
            visitLdcInsn(Handle(Opcodes.H_INVOKESTATIC, HELPERS, "deleteContents", "(${SYSTEM}Lokio/Path;)V", false))
            visitInsn(Opcodes.POP)
            visitInsn(Opcodes.RETURN)
        }
    }
}
