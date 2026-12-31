package com.lagradost.runtime.library

import com.lagradost.runtime.testsupport.GuardedWorld
import com.lagradost.runtime.testsupport.SyntheticClass
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.ClassReader
import org.objectweb.asm.ClassWriter
import org.objectweb.asm.Label
import org.objectweb.asm.Opcodes
import org.objectweb.asm.tree.ClassNode
import org.objectweb.asm.tree.LineNumberNode
import java.io.File
import java.nio.file.FileSystems
import java.nio.file.Files
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertSame
import kotlin.test.assertTrue

class LibraryPackerTest {

    @TempDir
    lateinit var folder: File

    /** Initialising a class has the JVM verify it, so this also proves that what was added fits. */
    @Test
    fun `every guarded class loads with its guards`() {
        val names = LibraryGuards.weavers().keys.filter { GuardedWorld.shared.loader.getResource(it.replace('.', '/') + ".class") != null }
        assertTrue(names.size >= LEAST_GUARDED)
        for (name in names) assertSame(GuardedWorld.shared.loader, Class.forName(name, true, GuardedWorld.shared.loader).classLoader, name)
    }

    /** A newer library may do it another way; then nobody knows what its guards are worth. */
    @Test
    fun `a class that is not what was reviewed is refused`() {
        val plain = SyntheticClass("org/example/Library").method("call", "()V") { visitInsn(Opcodes.RETURN) }.bytes()

        val nothingToGuard = assertFailsWith<IllegalStateException> { LibraryWeaver.weave(plain, GuardedClass("Library")) }
        val noSuchMethod = assertFailsWith<IllegalStateException> {
            LibraryWeaver.weave(plain, GuardedClass("Library", EntryGuard("find(Ljava/lang/Class;)V", 0, "checkMembers"), isGuardedByCall = false))
        }

        assertTrue(nothingToGuard.message!!.contains("no longer has a call to guard"))
        assertTrue(noSuchMethod.message!!.contains("no longer has find"))
    }

    @Test
    fun `libraries become two JARs, the first of two equal names counting`() {
        val first = SyntheticClass("org/example/Both").method("first", "()V") { visitInsn(Opcodes.RETURN) }.bytes()
        val second = SyntheticClass("org/example/Both").bytes()
        val missing = LibraryPacker.pack(
            listOf(
                library("example-1.0", "org/example/Both.class" to first, "META-INF/services/org.example.Part" to "org.example.One # one\n".toByteArray()),
                library("ui-desktop-1.0", "org/example/Both.class" to second, "org/example/Drawing.class" to SyntheticClass("org/example/Drawing").bytes()),
                library("other-1.0", "META-INF/services/org.example.Part" to "org.example.Two\norg.example.One".toByteArray()),
            ),
            folder,
        )

        assertEquals(LibraryGuards.weavers().keys, missing, "made-up libraries have none of the guarded classes")
        assertEquals(setOf("org/example/Both.class", "META-INF/services/org.example.Part", LIBRARIES), contents("main.jar").keys)
        assertEquals("example-1.0.jar\nui-desktop-1.0.jar\nother-1.0.jar", contents("main.jar").getValue(LIBRARIES).decodeToString())
        assertEquals(setOf("org/example/Drawing.class"), contents("ui.jar").keys)
        assertEquals("org.example.One\norg.example.Two", contents("main.jar").getValue("META-INF/services/org.example.Part").decodeToString())
        assertEquals(listOf("first"), methodsOf(contents("main.jar").getValue("org/example/Both.class")))
    }

    @Test
    fun `licences stay, by library, and what only a build reads goes`() {
        val licence = "a licence".toByteArray()
        LibraryPacker.pack(
            listOf(
                library("one-1.0", "META-INF/LICENSE" to licence, "LICENSE.txt" to licence, "META-INF/maven/org.example/one/pom.xml" to licence, "META-INF/SIGNER.SF" to licence),
                library("two-1.0", "META-INF/maven/org.example/two/LICENSE.txt" to licence, "META-INF/MANIFEST.MF" to licence, "module-info.class" to licence),
            ),
            folder,
        )

        val kept = listOf("one-1.0/LICENSE", "one-1.0/LICENSE.txt", "two-1.0/maven/org.example/two/LICENSE.txt")
        assertEquals(kept.map { "META-INF/licences/$it" }.toSet() + LIBRARIES, contents("main.jar").keys)
    }

    @Test
    fun `only the native libraries of this kind of PC are taken, out of the JARs`() {
        val systems = listOf("windows" to "Windows", "linux" to "Linux", "osx" to "Mac")
        val processors = listOf("x86_64", "aarch64")
        val entries = systems.flatMap { (small, large) ->
            processors.flatMap { listOf("META-INF/native/libtls-$small-$it.lib", "org/sqlite/native/$large/$it/sql-$large-$it.lib") }
        } + listOf("windows", "linux", "macos").flatMap { system -> listOf("x64", "arm64").flatMap { listOf("skiko-$system-$it.lib", "skiko-$system-$it.lib.sha256") } }

        LibraryPacker.pack(listOf(library("natives-1.0", *entries.map { it to byteArrayOf(1) }.toTypedArray())), folder)

        val here = System.getProperty("os.name").lowercase()
        val (small, large) = systems.single { (small, large) -> small in here || large.lowercase() in here }
        val processor = if (System.getProperty("os.arch") == "aarch64") "aarch64" else "x86_64"
        val drawing = "skiko-${if (small == "osx") "macos" else small}-${if (processor == "aarch64") "arm64" else "x64"}.lib"
        assertEquals(listOf("libtls-$small-$processor.lib", drawing, "sql-$large-$processor.lib"), File(folder, "native").list().orEmpty().sorted())
        assertEquals(setOf(LIBRARIES), contents("main.jar").keys)
    }

    @Test
    fun `a trimmed class works and still names its lines`() {
        val trimmed = DebugTrimmer.trim(classWithDebugging())

        val type = ClassNode().also { ClassReader(trimmed).accept(it, 0) }
        val method = type.methods.single { it.name == "failing" }
        assertEquals(emptyList(), method.localVariables.orEmpty())
        assertEquals(null, type.sourceDebug)
        assertEquals(listOf(7), method.instructions.filterIsInstance<LineNumberNode>().map { it.line })
        assertFalse("nameOfALocal" in trimmed.toString(Charsets.ISO_8859_1))
        val failure = assertFailsWith<Exception> { load("org.example.Debugged", trimmed).getMethod("failing").invoke(null) }.cause!!
        assertEquals(7, failure.stackTrace.first { it.methodName == "failing" }.lineNumber)
    }

    @Test
    fun `only the very libraries the build packed prove that the guards are there`() {
        val lib = File(folder, "lib")
        val packed = listOf("main.jar", "ui.jar").map { File(lib, it) }
        LibraryPacker.pack(listOf(library("one-1.0", CLASS to classNamed("first")), library("ui-1.0", "org/example/Drawing.class" to SyntheticClass("org/example/Drawing").bytes())), folder)
        val built = packed.associateWith(File::readBytes)
        fun gapWhen(classPath: List<File> = packed, change: () -> Unit = {}): String? {
            change()
            return LibraryGuards.findGap(classPath).also { built.forEach(File::writeBytes) }
        }
        val added = library("added-1.0", "org/example/Other.class" to classNamed("other")).let { it.copyTo(File(lib, it.name)) }

        assertEquals(null, gapWhen())
        assertEquals("[main.jar] is not as it was built", gapWhen { change(packed[0], CLASS, classNamed("other")) })
        assertEquals("[main.jar] is not as it was built", gapWhen { packed[1].copyTo(packed[0], overwrite = true) }, "one library in place of another")
        assertEquals("the libraries are [added-1.0.jar, main.jar, ui.jar] and should be [main.jar, ui.jar]", gapWhen(listOf(added) + packed))
        assertEquals("the libraries are [main.jar, ui.jar, added-1.0.jar] and should be [main.jar, ui.jar]", gapWhen(packed + added))
        assertEquals("the libraries are [main.jar] and should be [main.jar, ui.jar]", gapWhen(packed.take(1)))
        assertEquals("[ui.jar] is not as it was built", gapWhen { packed[1].delete() })
        assertEquals("[main.jar] is not as it was built", gapWhen { packed[0].writeBytes(ByteArray(9)) })
        val elsewhere = library("elsewhere-1.0")
        assertEquals("the libraries are [elsewhere-1.0.jar, main.jar, ui.jar] and should be [main.jar, ui.jar]", gapWhen(listOf(elsewhere) + packed))
        assertEquals("the libraries were not packed with guards", gapWhen { File(lib, LibraryGuards.SEALS).delete() })
    }

    private fun classNamed(method: String) = SyntheticClass("org/example/Both").method(method, "()V") { visitInsn(Opcodes.RETURN) }.bytes()

    private fun change(jar: File, entry: String, bytes: ByteArray) =
        FileSystems.newFileSystem(jar.toPath()).use { Files.write(it.getPath(entry), bytes) }

    private fun library(name: String, vararg entries: Pair<String, ByteArray>): File {
        val jar = File(folder, "$name.jar")
        ZipOutputStream(jar.outputStream()).use { zip ->
            for ((entry, bytes) in entries.toList() + ("empty/" to byteArrayOf())) {
                zip.putNextEntry(ZipEntry(entry))
                zip.write(bytes)
            }
        }
        return jar
    }

    private fun contents(jar: String): Map<String, ByteArray> = ZipFile(File(folder, "lib/$jar")).use { zip ->
        zip.entries().asSequence().associate { it.name to zip.getInputStream(it).readBytes() }
    }

    private fun methodsOf(bytes: ByteArray) = ClassNode().also { ClassReader(bytes).accept(it, 0) }.methods.map { it.name }.filter { it != "<init>" }

    private fun load(name: String, bytes: ByteArray) = object : ClassLoader(null) {
        override fun findClass(asked: String) = defineClass(asked, bytes, 0, bytes.size)
    }.loadClass(name)

    private fun classWithDebugging(): ByteArray {
        val writer = ClassWriter(ClassWriter.COMPUTE_MAXS)
        writer.visit(Opcodes.V11, Opcodes.ACC_PUBLIC, "org/example/Debugged", null, "java/lang/Object", null)
        writer.visitSource("Debugged.kt", "SMAP of inlined code")
        writer.visitMethod(Opcodes.ACC_PUBLIC or Opcodes.ACC_STATIC, "failing", "()V", null, null).apply {
            val (start, end) = List(2) { Label() }
            visitCode()
            visitLabel(start)
            visitLineNumber(7, start)
            visitInsn(Opcodes.ACONST_NULL)
            visitVarInsn(Opcodes.ASTORE, 0)
            visitVarInsn(Opcodes.ALOAD, 0)
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, "java/lang/Object", "hashCode", "()I", false)
            visitInsn(Opcodes.POP)
            visitInsn(Opcodes.RETURN)
            visitLabel(end)
            visitLocalVariable("nameOfALocal", "Ljava/lang/Object;", null, start, end, 0)
            visitMaxs(0, 0)
            visitEnd()
        }
        writer.visitEnd()
        return writer.toByteArray()
    }

    private companion object {
        const val CLASS = "org/example/Both.class"
        const val LIBRARIES = "META-INF/licences/libraries.txt"

        /** Some of the libraries come with the sidecar only; its own tests look for all of them. */
        const val LEAST_GUARDED = 30
    }
}
