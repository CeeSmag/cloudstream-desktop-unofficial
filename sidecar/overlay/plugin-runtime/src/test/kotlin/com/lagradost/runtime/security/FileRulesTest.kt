package com.lagradost.runtime.security

import com.lagradost.runtime.loader.PluginBytecodeTransformer
import com.lagradost.runtime.loader.SafePluginClassLoader
import com.lagradost.runtime.loader.stubs.FileAccessStub
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.testsupport.CompiledPlugins
import com.lagradost.runtime.testsupport.GuardedWorld
import com.lagradost.runtime.testsupport.OpenJdk
import com.lagradost.runtime.testsupport.SyntheticClass
import com.lagradost.runtime.testsupport.SyntheticJar
import com.lagradost.runtime.testsupport.ask
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.ClassReader
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import org.objectweb.asm.tree.ClassNode
import org.objectweb.asm.tree.MethodInsnNode
import org.objectweb.asm.tree.MethodNode
import java.io.File
import java.lang.reflect.Modifier
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Plugins keep to their own folder, whichever member of the JDK or a library opens the file. */
class FileRulesTest {

    @TempDir
    lateinit var tempDir: File

    private val world = GuardedWorld.shared

    @Test
    fun `nothing outside the plugin's folder is opened, changed or told about`() {
        assertTrue(world.plugins("names", tempDir, REFUSED, "RefusedFiles").size >= 70)

        assertEquals(emptyList(), world.plugins("waysLeftOpen", tempDir, REFUSED, "RefusedFiles"))
        assertEquals(LEFT, leftOutside(), "written, deleted or moved")
    }

    @Test
    fun `also by a jar nobody transformed`() {
        assertEquals(emptyList(), world.plugins("waysLeftOpenUntransformed", tempDir, REFUSED, "RefusedFiles"))
        assertEquals(LEFT, leftOutside(), "written, deleted or moved")
    }

    private fun leftOutside() = File(tempDir, "outside").walk().filter { it.isFile }.map { it.name }.toSortedSet().toList()

    /** Making a `File` and the streams of files were checked for them before, and still are. */
    @Test
    fun `trusted plugins are left alone`() {
        val refused = world.plugins("closedToTrusted", tempDir, REFUSED, "RefusedFiles").map { it.substringBefore(':') }

        assertEquals(CHECKED_FOR_EVERYONE, refused)
        val failed = world.plugins("failuresWhenTrusted", tempDir, ORDINARY, "OrdinaryFiles").map { it.substringBefore(':') }
        assertEquals(listOf("foldersOfPlainContext"), failed, "refused before as well")
    }

    @Test
    fun `ordinary use of files works`() {
        assertTrue(world.plugins("names", tempDir, ORDINARY, "OrdinaryFiles").size >= 20)

        assertEquals(emptyList(), world.plugins("failures", tempDir, ORDINARY, "OrdinaryFiles"))
        val outside = tempDir.walk().filter { it.isFile && !it.startsWith(File(tempDir, "app/Extensions/UnknownPlugin/storage")) && it.extension != "jar" }
        assertEquals(emptyList(), outside.toList())
    }

    /** Only the plugin sandbox of Windows refuses it, which no test here runs in: see `FileAccessStub.newTempFile`. */
    @Test
    fun `temporary files are not made the way the sandbox refuses`() {
        val stub = ClassNode().also { type ->
            checkNotNull(FileAccessStub::class.java.getResourceAsStream("FileAccessStub.class")).use { ClassReader(it).accept(type, 0) }
        }
        val calls = stub.methods.flatMap { method -> method.instructions.filterIsInstance<MethodInsnNode>().map { "${it.owner}.${it.name}" } }

        assertTrue("java/nio/file/Files.createTempFile" in calls)
        assertFalse("java/io/File.createTempFile" in calls)
    }

    @Test
    fun `every method of a File has a stand-in or only describes`() {
        val replaced = FileRules.redirects().keys.filter { it.owner == "java/io/File" }
        val members = File::class.java.declaredMethods.filter { Modifier.isPublic(it.modifiers) && !it.isSynthetic }
            .map { MemberRef("java/io/File", it.name, Type.getMethodDescriptor(it)) }

        assertEquals(emptyList(), members.filter { it !in replaced && it.name !in FileRules.DESCRIBING })
        assertEquals(emptyList(), replaced.filter { it !in members }, "not in this JDK")
        assertEquals(emptyList(), replaced.filter { it.name in FileRules.DESCRIBING })
    }

    @Test
    fun `every member of the JDK that is handed a file or a path has a check or a stand-in`() {
        val handed = openMembers().filter { (ref, _) -> TYPES.any { it in ref.descriptor.substringBefore(')') } && ref.owner != "java/io/File" }

        assertTrue(handed.size > 25, "only ${handed.size}")
        assertEquals(emptyList(), handed.map { it.first }.filterNot(::isGuarded))
    }

    /** Followed within the class: that is as far as the JDK's own constructors go. */
    @Test
    fun `every member of the JDK that opens what a text names has a check, a stand-in or a review`() {
        val byText = openMembers().filter { (ref, body) -> TEXTS.any { it in ref.descriptor.substringBefore(')') } && opensAFile(body.first, body.second) }
            .map { it.first }

        val unguarded = byText.filterNot(::isGuarded).map { "${it.owner}.${it.name}" }.toSortedSet()
        assertTrue(byText.size > 20, "only ${byText.size}")
        assertEquals(REVIEWED.keys.toSortedSet(), unguarded)
    }

    private fun isGuarded(ref: MemberRef) = FileRules.checksFor(ref).isNotEmpty() || CallRewrites.redirectFor(ref) != null ||
        ref.owner == "java/io/File" && ref.name == "<init>"

    private fun openMembers(): List<Pair<MemberRef, Pair<ClassNode, MethodNode>>> = OpenJdk.classes.filter { it.access and Opcodes.ACC_PUBLIC != 0 }
        .flatMap { type -> type.methods.filter { it.access and VISIBLE != 0 }.map { MemberRef(type.name, it.name, it.desc) to (type to it) } }

    private fun opensAFile(type: ClassNode, method: MethodNode, seen: MutableSet<MethodNode> = mutableSetOf()): Boolean = seen.add(method) &&
        method.instructions.filterIsInstance<MethodInsnNode>().any { call ->
            isOpener(call) || call.owner == type.name && type.methods.any { it.name == call.name && it.desc == call.desc && opensAFile(type, it, seen) }
        }

    private fun isOpener(call: MethodInsnNode) = call.owner in OPENERS && call.name == "<init>" ||
        call.owner == "java/nio/file/Files" || call.owner == "java/nio/file/Path" && call.name == "of" || call.owner == "java/nio/file/Paths"

    @Test
    fun `a class of the jar with a library's name hides nothing`() {
        val fake = SyntheticClass("kotlin/io/FilesKt").method("readText", READ_TEXT) { answer("fake") }
        val user = SyntheticClass("com/example/files/User").method("read", READ_TEXT) {
            visitVarInsn(Opcodes.ALOAD, 0)
            visitVarInsn(Opcodes.ALOAD, 1)
            visitMethodInsn(Opcodes.INVOKESTATIC, "kotlin/io/FilesKt", "readText", READ_TEXT, false)
            visitInsn(Opcodes.ARETURN)
        }
        val jar = SyntheticJar.write(tempDir, "fake", fake, user).also { PluginBytecodeTransformer.transform(it) }
        val outside = File(tempDir, "secret.txt").apply { writeText("secret") }

        CompiledPlugins(tempDir).use { plugins ->
            val read = plugins.load(jar, "com.example.files.User").getMethod("read", File::class.java, java.nio.charset.Charset::class.java)
            val refusal = assertFailsWith<java.lang.reflect.InvocationTargetException> { read.invoke(null, outside, Charsets.UTF_8) }
            assertTrue(refusal.targetException is SecurityException, "${refusal.targetException}")
        }
    }

    /** The second time over a class, a check directly before the call is enough; one that can be jumped past is not. */
    @Test
    fun `a check that a jump can pass does not count`() {
        val open = "(Ljava/lang/String;)V"
        fun user(isJumpedPast: Boolean) = SyntheticClass("com/example/files/User").method("open", open) {
            val call = org.objectweb.asm.Label()
            visitTypeInsn(Opcodes.NEW, "java/util/Formatter")
            visitInsn(Opcodes.DUP)
            visitVarInsn(Opcodes.ALOAD, 0)
            if (isJumpedPast) {
                visitVarInsn(Opcodes.ALOAD, 0)
                visitJumpInsn(Opcodes.IFNONNULL, call)
            }
            visitMethodInsn(Opcodes.INVOKESTATIC, FileRules.STUB, "guardPath", "(Ljava/lang/String;)Ljava/lang/String;", false)
            visitLabel(call)
            visitMethodInsn(Opcodes.INVOKESPECIAL, "java/util/Formatter", "<init>", open, false)
            visitInsn(Opcodes.POP)
            visitInsn(Opcodes.RETURN)
        }
        for (isJumpedPast in listOf(true, false)) {
            val jar = SyntheticJar.write(tempDir, "jump$isJumpedPast", user(isJumpedPast))
            CompiledPlugins(tempDir).use { plugins ->
                val way = plugins.load(jar, "com.example.files.User").getMethod("open", String::class.java)
                val refusal = assertFailsWith<java.lang.reflect.InvocationTargetException> { way.invoke(null, File(tempDir, "written.txt").path) }
                assertTrue(refusal.targetException is SecurityException, "${refusal.targetException}")
            }
        }
        assertFalse(File(tempDir, "written.txt").exists())
    }

    /** Each plugin's folder is found once and then remembered, by whichever thread comes first. */
    @Test
    fun `many threads and two plugins at once keep to their own folders`() {
        val world = GuardedWorld.shared
        repeat(5) { round ->
            assertEquals(emptyList(), world.plugins("foldersTogether", File(tempDir, "round$round").apply { mkdirs() }, ORDINARY, "OrdinaryFiles"))
        }
    }

    @Test
    fun `the guards' own settings are closed to plugins`() {
        val stubs = "com/lagradost/runtime/loader/stubs"
        val calls = listOf(
            "$stubs/PluginFileSecurityStub.getStorageRootForPlugin(Ljava/lang/String;)Ljava/io/File;",
            "$stubs/PluginFileSecurityStub.grantAllowedPath(Ljava/lang/String;Ljava/io/File;)V",
            "$stubs/PluginFileSecurityStub.setCustomBaseDir(Ljava/io/File;)V",
            "$stubs/CloudflareSolver.setExchangeDir(Ljava/io/File;)V",
            "$stubs/ReflectionStub.isReflectionAllowed(Ljava/lang/Class;Ljava/lang/String;)Z",
        )
        for ((number, call) in calls.withIndex()) {
            val (owner, name, descriptor) = Regex("(.*)\\.(\\w+)(\\(.*)").matchEntire(call)!!.destructured
            val user = SyntheticClass("com/example/files/User").method("call", "()V") {
                for (type in Type.getArgumentTypes(descriptor)) visitInsn(Opcodes.ACONST_NULL)
                visitMethodInsn(Opcodes.INVOKESTATIC, owner, name, descriptor, false)
                if (!descriptor.endsWith("V")) visitInsn(Opcodes.POP)
                visitInsn(Opcodes.RETURN)
            }
            val jar = SyntheticJar.write(tempDir, "settings$number", user).also { PluginBytecodeTransformer.transform(it) }

            assertTrue(PluginSecurityVerifier.collectFindings(jar, "probe-plugin").violations.any { name in it }, call)
            CompiledPlugins(tempDir).use { assertFailsWith<SecurityException>(call) { it.load(jar, "com.example.files.User").ask("call") } }
        }
    }

    @Test
    fun `other ways to a file system are closed by name and to reflection`() {
        val closed = listOf(
            "okio.FileSystem", "okio.JvmSystemFileSystem", "okio.internal.ResourceFileSystem", "kotlin.io.path.PathsKt",
            "kotlinx.io.files.FileSystemJvmKt", "com.android.dex.Dex", "com.android.dx.command.dexer.Main",
        )
        for (name in closed) {
            assertFalse(PluginSecurityPolicy.isClassAllowed(name), name)
            assertTrue(PluginSecurityPolicy.isClassAllowed(name, isTrusted = true), "unchanged for trusted: $name")
            assertFailsWith<Throwable>(name) { SafePluginClassLoader(javaClass.classLoader).loadClass(name) }
        }
    }

    /** What the tables name has to be there, or a call would fail that worked before. */
    @Test
    fun `every check and stand-in exists`() {
        val functions = FileAccessStub::class.java.declaredMethods.filter { Modifier.isStatic(it.modifiers) }.map { it.name + Type.getMethodDescriptor(it) }
        val wanted = FileRules.redirects().values.map { it.name + it.descriptor } + FileRules.Check.entries.map { it.function + it.descriptor } +
            FileRules.CHILD_CHECKS.map { it.name + it.descriptor }

        assertEquals(emptyList(), wanted.filter { it !in functions })
    }

    private fun org.objectweb.asm.MethodVisitor.answer(text: String) {
        visitLdcInsn(text)
        visitInsn(Opcodes.ARETURN)
    }

    private companion object {
        const val REFUSED = "com.example.files.refused"
        const val ORDINARY = "com.example.files.ordinary"
        const val READ_TEXT = "(Ljava/io/File;Ljava/nio/charset/Charset;)Ljava/lang/String;"
        const val VISIBLE = Opcodes.ACC_PUBLIC or Opcodes.ACC_PROTECTED
        val LEFT = listOf("a.txt", "delete.txt", "read.json", "rename.txt", "some.p12", "some.zip")
        val TYPES = listOf("Ljava/io/File;", "Ljava/nio/file/Path;")
        val TEXTS = listOf("Ljava/lang/String;", "Ljava/net/URI;", "Ljava/net/URL;", "Ljava/lang/CharSequence;")
        val CHECKED_FOR_EVERYONE = listOf("input", "inputByText", "lines", "shiftyInput")
        val OPENERS = setOf(
            "java/io/File", "java/io/FileInputStream", "java/io/FileOutputStream", "java/io/RandomAccessFile", "java/io/FileReader",
            "java/io/FileWriter", "java/util/zip/ZipFile", "java/util/jar/JarFile",
        )
        val REVIEWED = mapOf<String, String>()
    }
}
