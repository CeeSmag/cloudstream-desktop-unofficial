package com.lagradost.runtime.loader

import com.googlecode.d2j.Method
import com.googlecode.d2j.dex.writer.DexFileWriter
import com.googlecode.d2j.reader.Op
import com.lagradost.runtime.security.PluginSecurityBlockedException
import com.lagradost.runtime.testsupport.SyntheticClass
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.Opcodes
import java.io.File
import java.util.UUID
import java.util.zip.CRC32
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream
import kotlin.test.assertContains
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

/**
 * A plugin file can hold the same class more than once: in two dex files, as a class file beside the dex,
 * twice under one name. Whatever is in there, the verifier has read what the loader then loads.
 */
class PackedPluginTest {

    @TempDir
    lateinit var tempDir: File

    private val name = "ExamplePlugin" + UUID.randomUUID().toString().replace("-", "").take(12)
    private val main = "com/example/$name"

    @Test
    fun `of a class in two dex files the one that is loaded is the one that was judged`() {
        for ((first, second) in listOf(true to false, false to true)) {
            val plugin = packed("classes.dex" to dex(main, first), "classes2.dex" to dex(main, second))

            val answer = runCatching { answerOf(plugin) }

            // The first dex file wins, as on Android; the refused text is what the verifier looks for.
            if (first) assertTrue(answer.exceptionOrNull() is PluginSecurityBlockedException, "$answer") else assertEquals(HARMLESS, answer.getOrThrow())
        }
    }

    @Test
    fun `a class only in a second dex file is judged too`() {
        val plugin = packed("classes.dex" to dex(main, isRefused = false), "classes2.dex" to dex("com/example/Second", isRefused = true))

        val refused = assertFailsWith<PluginSecurityBlockedException> { answerOf(plugin) }

        assertContains(refused.violations.single(), "com.example.Second")
    }

    @Test
    fun `class files beside the dex are what is judged and loaded`() {
        assertEquals(HARMLESS, answerOf(packed("classes.dex" to dex(main, isRefused = true), "$main.class" to type(main, isRefused = false))))
        assertFailsWith<PluginSecurityBlockedException> {
            answerOf(packed("classes.dex" to dex(main, isRefused = false), "$main.class" to type(main, isRefused = true)))
        }
        // It does not matter which class it is, or that the dex has the plugin's own.
        assertFailsWith<PluginSecurityBlockedException> {
            answerOf(packed("classes.dex" to dex(main, isRefused = false), "com/example/Other.class" to type("com/example/Other", isRefused = true)))
        }
    }

    /** A zip gives the folder `A.class/` when it is asked for `A.class`, and a folder may have bytes. */
    @Test
    fun `a class that is a folder is not loaded`() {
        val plugin = packed("com/example/Other.class" to type("com/example/Other", isRefused = false), "$main.class/" to type(main, isRefused = true))

        assertFailsWith<ClassNotFoundException> { answerOf(plugin) }
    }

    @Test
    fun `nor one for another version of Java`() {
        val plugin = packed(
            "META-INF/MANIFEST.MF" to "Manifest-Version: 1.0\nMulti-Release: true\n\n".toByteArray(),
            "com/example/Other.class" to type("com/example/Other", isRefused = false),
            "META-INF/versions/11/$main.class" to type(main, isRefused = false),
        )

        assertFailsWith<ClassNotFoundException> { answerOf(plugin) }
    }

    @Test
    fun `a file with a class twice under one name is not loaded`() {
        // Same length, so that only the name has to be written over.
        val twin = main.dropLast(1) + if (main.endsWith("0")) "1" else "0"
        val plugin = packed("$main.class" to type(main, isRefused = false), "$twin.class" to type(main, isRefused = true))
        plugin.writeBytes(plugin.readBytes().replacing(twin.toByteArray(), main.toByteArray()))

        assertTrue(runCatching { answerOf(plugin) }.isFailure)
    }

    /** Which classes there are is read from the end of a zip, and their bytes in the order they lie there. */
    @Test
    fun `an entry that is only in one of a zip's two lists brings nothing past the verifier`() {
        val plugin = packed("$main.class" to type(main, isRefused = false), "com/example/Hidden.class" to type("com/example/Hidden", isRefused = true))
        val bytes = plugin.readBytes()
        val inTheEnd = bytes.lastIndexOf("com/example/Hidden.class".toByteArray())
        plugin.writeBytes(bytes.copyOf().also { "com/example/Hidden.clasz".toByteArray().copyInto(it, inTheEnd) })

        val outcome = runCatching { answerOf(plugin) }

        assertTrue(outcome.isFailure || loadedClasses(plugin).none { "Hidden" in it }, "$outcome")
    }

    /** What the plugin's class says once it went the whole way: converted, rewritten, verified, loaded. */
    private fun answerOf(plugin: File): Any? {
        val jar = ExtensionLoader.transpileOrVerify(plugin).jarToLoad
        return CompatPluginClassLoader(arrayOf(jar.toURI().toURL()), SafePluginClassLoader(javaClass.classLoader)).use { loader ->
            loader.loadClass(main.replace('/', '.')).getMethod("answer").invoke(null)
        }
    }

    private fun loadedClasses(plugin: File) = ZipFile(ExtensionLoader.transpileOrVerify(plugin).jarToLoad).use { zip -> zip.entries().toList().map { it.name } }

    private fun packed(vararg entries: Pair<String, ByteArray>): File = File(tempDir, "$name.cs3").also { file ->
        ZipOutputStream(file.outputStream()).use { zip ->
            val manifest = """{"pluginClassName":"com.example.$name","internalName":"$name","name":"$name"}"""
            for ((path, bytes) in listOf("manifest.json" to manifest.toByteArray()) + entries) {
                // Stored: a folder's bytes cannot be compressed.
                val entry = ZipEntry(path).apply {
                    method = ZipEntry.STORED
                    size = bytes.size.toLong()
                    crc = CRC32().apply { update(bytes) }.value
                }
                zip.putNextEntry(entry)
                zip.write(bytes)
                zip.closeEntry()
            }
        }
    }

    /** With a class whose `answer()` is a text; the verifier refuses the name of a class that starts programs. */
    private fun dex(className: String, isRefused: Boolean): ByteArray {
        val writer = DexFileWriter()
        writer.visit(Opcodes.ACC_PUBLIC, "L$className;", "Ljava/lang/Object;", null).apply {
            visitMethod(Opcodes.ACC_PUBLIC or Opcodes.ACC_STATIC, Method("L$className;", "answer", emptyArray(), "Ljava/lang/String;")).apply {
                visitCode().apply {
                    visitRegister(1)
                    visitConstStmt(Op.CONST_STRING, 0, textOf(isRefused))
                    visitStmt1R(Op.RETURN_OBJECT, 0)
                    visitEnd()
                }
                visitEnd()
            }
            visitEnd()
        }
        writer.visitEnd()
        return writer.toByteArray()
    }

    private fun type(className: String, isRefused: Boolean): ByteArray = SyntheticClass(className)
        .method("answer", "()Ljava/lang/String;") { visitLdcInsn(textOf(isRefused)); visitInsn(Opcodes.ARETURN) }.bytes()

    private fun textOf(isRefused: Boolean) = if (isRefused) "java.lang.ProcessBuilder" else HARMLESS

    private fun ByteArray.lastIndexOf(part: ByteArray): Int = (size - part.size downTo 0).first { at -> part.indices.all { this[at + it] == part[it] } }

    private fun ByteArray.replacing(old: ByteArray, new: ByteArray): ByteArray {
        val changed = copyOf()
        for (at in 0..size - old.size) if (old.indices.all { this[at + it] == old[it] }) new.copyInto(changed, at)
        return changed
    }

    private companion object {
        const val HARMLESS = "made up"
    }
}
