package com.lagradost.runtime.loader

import com.lagradost.runtime.loader.stubs.ExecutorsStub
import com.lagradost.runtime.loader.stubs.RuntimeStub
import com.lagradost.runtime.security.CallRewrites
import com.lagradost.runtime.security.GuardedMemberPolicy
import com.lagradost.runtime.security.PluginSecurityPolicy
import com.lagradost.runtime.security.PluginSecurityVerifier
import com.lagradost.runtime.testsupport.CompiledPlugins
import com.lagradost.runtime.testsupport.SyntheticClass
import com.lagradost.runtime.testsupport.SyntheticJar
import com.lagradost.runtime.testsupport.ask
import okhttp3.OkHttpClient
import okhttp3.Request
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.BeforeEach
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.ClassReader
import org.objectweb.asm.Handle
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import org.objectweb.asm.tree.ClassNode
import org.objectweb.asm.tree.InvokeDynamicInsnNode
import org.objectweb.asm.tree.LdcInsnNode
import org.objectweb.asm.tree.MethodInsnNode
import org.objectweb.asm.tree.MethodNode
import java.io.File
import java.io.IOException
import java.lang.invoke.MethodHandle
import java.lang.reflect.Constructor
import java.lang.reflect.Executable
import java.lang.reflect.Method
import java.lang.reflect.Modifier
import java.net.InetAddress
import java.net.ServerSocket
import java.net.SocketTimeoutException
import java.net.URI
import java.nio.file.FileSystems
import java.nio.file.Files
import java.util.concurrent.ExecutorService
import java.util.concurrent.ThreadPoolExecutor
import java.util.zip.ZipFile
import kotlin.test.assertContains
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * A method handle does what a call would do: the same stand-ins, the same refusals.
 *
 * The first half runs an ordinary plugin with method references. The last test sends every member of
 * every open JDK and OkHttp type through the real transformer twice, as a call and as a handle, and
 * fails when a replacement holds for one of them only.
 */
class HandleBridgesTest {

    @TempDir
    lateinit var tempDir: File

    private lateinit var plugins: CompiledPlugins

    @BeforeEach
    fun open() {
        plugins = CompiledPlugins(tempDir)
    }

    @AfterEach
    fun close() {
        plugins.close()
    }

    @Test
    fun `method references of an ordinary plugin reach the stand-ins`() = assertStandIns(plugins.install(HANDLES, REFERENCES))

    @Test
    fun `also in a jar that came past the transformer`() = assertStandIns(plugins.load(plugins.jarOf(HANDLES), "$HANDLES.$REFERENCES"))

    private fun assertStandIns(plugin: Class<*>) {
        assertGuarded(plugin.ask("client") as OkHttpClient)
        assertGuarded(plugin.ask("clientOfBuilder") as OkHttpClient)
        for (pool in listOf("pool", "poolOfSize").map { plugin.ask(it) as ExecutorService }) {
            assertTrue((pool as ThreadPoolExecutor).maximumPoolSize <= ExecutorsStub.MAX_POOL_THREADS, "$pool")
            pool.shutdownNow()
        }
        assertEquals("UTC", (plugin.ask("zone") as java.util.TimeZone).id)
        assertEquals("UTC", (plugin.ask("zoneId") as java.time.ZoneId).id)
        assertEquals(java.util.Locale.US, plugin.ask("locale"))
        assertEquals(RuntimeStub.availableProcessors(Runtime.getRuntime()), plugin.ask("processors"))
        assertNull(plugin.ask("variable"))
        for (refused in listOf("openLocalFile", "lookUpLocalName", "fileOutside")) assertFailsWith<SecurityException>(refused) { plugin.ask(refused) }
        assertTrue((plugin.ask("fileInside") as File).path.startsWith(tempDir.canonicalPath))
        assertEquals("HELLO", plugin.ask("ownFunction"))
        assertEquals(3, plugin.ask("ownObject"))
    }

    /** Asks for a page of this computer and of the home network; nobody must knock on the door here. */
    private fun assertGuarded(client: OkHttpClient) {
        ServerSocket(0, 1, InetAddress.getLoopbackAddress()).use { door ->
            door.soTimeout = 200
            for (address in listOf("http://127.0.0.1:${door.localPort}/", "http://10.0.0.1:9/", "http://192.168.1.1:9/")) {
                val request = Request.Builder().url(address).build()
                assertRefused(address) { client.newCall(request).execute().close() }
            }
            assertRefused("localhost") { client.dns.lookup("localhost") }
            assertFailsWith<SocketTimeoutException> { door.accept() }
        }
    }

    /** In the way an HTTP library understands, see `RefusedCallsTest`. */
    private fun assertRefused(address: String, call: () -> Unit) =
        assertContains(assertFailsWith<IOException>(address, call).message.orEmpty(), Regex("Plugin Security: .*[Ll]ocal network .* is blocked!"))

    @Test
    fun `the compiler does make handles of these references`() {
        val handles = ZipFile(plugins.jarOf(HANDLES)).use { zip ->
            node(zip.getInputStream(zip.getEntry("com/example/handles/MethodReferences.class")).readBytes())
        }.methods.flatMap { it.instructions.filterIsInstance<InvokeDynamicInsnNode>() }.flatMap { it.bsmArgs.toList() }.filterIsInstance<Handle>()

        val members = handles.map { "${it.owner}.${it.name}" }
        for (expected in listOf("okhttp3/OkHttpClient\$Builder.build", "java/util/concurrent/Executors.newCachedThreadPool", "java/util/TimeZone.getDefault", "java/io/File.<init>")) {
            assertTrue(expected in members, "$expected is not in $members")
        }
    }

    @Test
    fun `handles as constants reach the stand-ins, in classes and interfaces`() {
        val build = Handle(Opcodes.H_INVOKEVIRTUAL, "okhttp3/OkHttpClient\$Builder", "build", "()Lokhttp3/OkHttpClient;", false)
        for (isInterface in listOf(false, true)) {
            val loaded = plugins.load(handleJar("constants$isInterface", isInterface, build), "com.example.handles.Constants")
            val client = (loaded.getMethod("plain").invoke(null) as MethodHandle).invokeWithArguments(OkHttpClient.Builder())
            assertGuarded(client as OkHttpClient)
        }
    }

    /** A class or interface that gives [handle] away (a dynamic constant needs a type closed to plugins). */
    private fun handleJar(name: String, isInterface: Boolean, handle: Handle): File {
        val constants = object {
            val writer = org.objectweb.asm.ClassWriter(org.objectweb.asm.ClassWriter.COMPUTE_FRAMES or org.objectweb.asm.ClassWriter.COMPUTE_MAXS)
            fun method(name: String, descriptor: String, body: MethodVisitor.() -> Unit) =
                writer.visitMethod(Opcodes.ACC_PUBLIC or Opcodes.ACC_STATIC, name, descriptor, null, null).run {
                    visitCode()
                    body()
                    visitMaxs(0, 0)
                    visitEnd()
                }
        }
        val access = Opcodes.ACC_PUBLIC or if (isInterface) Opcodes.ACC_INTERFACE or Opcodes.ACC_ABSTRACT else 0
        constants.writer.visit(Opcodes.V17, access, "com/example/handles/Constants", null, "java/lang/Object", null)
        constants.method("plain", "()Ljava/lang/Object;") {
            visitLdcInsn(handle)
            visitInsn(Opcodes.ARETURN)
        }
        constants.writer.visitEnd()
        val jar = File(tempDir, "$name.jar")
        java.util.zip.ZipOutputStream(jar.outputStream()).use { zip ->
            zip.putNextEntry(java.util.zip.ZipEntry("com/example/handles/Constants.class"))
            zip.write(constants.writer.toByteArray())
        }
        return jar.also { PluginBytecodeTransformer.transform(it) }
    }

    @Test
    fun `the verifier refuses a handle the transformer never saw, and accepts what it makes of it`() {
        for ((ref, rule) in CallRewrites.all()) {
            val tag = if (rule.instance) Opcodes.H_INVOKEVIRTUAL else Opcodes.H_INVOKESTATIC
            val holder = SyntheticClass("com/example/handles/Holder").method("hold", "()V") {
                visitLdcInsn(Handle(tag, ref.owner, ref.name, ref.descriptor, false))
                visitInsn(Opcodes.POP)
                visitInsn(Opcodes.RETURN)
            }
            val jar = SyntheticJar.write(tempDir, "holder", holder)
            val before = PluginSecurityVerifier.collectFindings(jar, "probe-plugin").violations
            assertTrue(before.any { "MethodHandle" in it }, "$ref: $before")

            PluginBytecodeTransformer.transform(jar)

            val after = PluginSecurityVerifier.collectFindings(jar, "probe-plugin").violations
            assertEquals(emptyList(), after, "$ref")
        }
    }

    @Test
    fun `a member is found behind the name of a subclass`() {
        val own = SyntheticClass("com/example/handles/Zone", "java/util/TimeZone").method("getDefault", "()V") { visitInsn(Opcodes.RETURN) }
        val zone = "()Ljava/util/TimeZone;"
        val names = SyntheticClass("com/example/handles/Names")
            .method("library", zone) { callAndReturn("java/util/SimpleTimeZone", "getDefault", zone) }
            .method("own", zone) { callAndReturn("com/example/handles/Zone", "getDefault", zone) }
            .method("zoneId", "()Ljava/time/ZoneId;") { callAndReturn("java/time/ZoneOffset", "systemDefault", "()Ljava/time/ZoneId;") }
            .method("handle", "()Ljava/lang/Object;") {
                visitLdcInsn(Handle(Opcodes.H_INVOKESTATIC, "com/example/handles/Zone", "getDefault", zone, false))
                visitInsn(Opcodes.ARETURN)
            }
        val jar = SyntheticJar.write(tempDir, "names", own, names).also { PluginBytecodeTransformer.transform(it) }

        val loaded = plugins.load(plugins.verified(jar), "com.example.handles.Names")

        assertEquals("UTC", (loaded.ask("library") as java.util.TimeZone).id)
        assertEquals("UTC", (loaded.ask("own") as java.util.TimeZone).id)
        assertEquals("UTC", (loaded.ask("zoneId") as java.time.ZoneId).id)
        assertEquals("UTC", ((loaded.ask("handle") as MethodHandle).invokeWithArguments() as java.util.TimeZone).id)
    }

    @Test
    fun `a plugin's own member of the same name stays its own`() {
        val zone = "()Ljava/util/TimeZone;"
        val own = SyntheticClass("com/example/handles/Zone", "java/util/TimeZone").method("getDefault", zone) {
            visitInsn(Opcodes.ACONST_NULL)
            visitInsn(Opcodes.ARETURN)
        }
        val names = SyntheticClass("com/example/handles/Names").method("own", zone) { callAndReturn("com/example/handles/Zone", "getDefault", zone) }
        val jar = SyntheticJar.write(tempDir, "ownname", own, names).also { PluginBytecodeTransformer.transform(it) }

        assertTrue("com/example/handles/Zone.getDefault $zone" in SyntheticJar.calls(jar))
    }

    @Test
    fun `transforming twice adds no second bridge and no second check`() {
        for ((name, file) in listOf(HANDLES to REFERENCES, "com.example.files.ordinary" to "OrdinaryFiles", "com.example.files.refused" to "RefusedFiles")) {
            val jar = plugins.transformed(plugins.jarOf(name))
            val once = SyntheticJar.calls(jar)

            assertEquals(once, SyntheticJar.calls(plugins.transformed(jar)), file)
        }
    }

    private fun MethodVisitor.callAndReturn(owner: String, name: String, descriptor: String) {
        visitMethodInsn(Opcodes.INVOKESTATIC, owner, name, descriptor, false)
        visitInsn(Opcodes.ARETURN)
    }

    @Test
    fun `every replacement of a call holds for a handle as well`() {
        val members = openTypes().flatMap { type -> publicMembers(type) }
        assertTrue(members.size > 10_000, "only ${members.size} members")
        val calls = SyntheticClass("com/example/handles/Calls")
        val handles = SyntheticClass("com/example/handles/Handles")
        val jars = members.chunked(MEMBERS_PER_CLASS).flatMapIndexed { index, part ->
            listOf(
                SyntheticClass("${calls.internalName}$index").apply { part.forEachIndexed { number, member -> method("m$number", "()V") { member.call(this) } } },
                SyntheticClass("${handles.internalName}$index").apply { part.forEachIndexed { number, member -> method("m$number", "()V") { member.hold(this) } } },
            )
        }
        val jar = SyntheticJar.write(tempDir, "every", *jars.toTypedArray()).also { PluginBytecodeTransformer.transform(it) }

        val wrong = mutableListOf<String>()
        var replaced = 0
        ZipFile(jar).use { zip ->
            fun read(name: String) = node(zip.getInputStream(zip.getEntry("$name.class")).readBytes())
            members.chunked(MEMBERS_PER_CLASS).forEachIndexed { index, part ->
                val called = read("${calls.internalName}$index")
                val held = read("${handles.internalName}$index")
                part.forEachIndexed { number, member ->
                    val byCall = called.callsIn("m$number")
                    val handle = held.methods.single { it.name == "m$number" }.instructions.filterIsInstance<LdcInsnNode>().single().cst as Handle
                    if (byCall != listOf(member.text)) replaced++
                    val byHandle = if (handle.owner == held.name) held.callsIn(handle.name) else listOf("${handle.owner}.${handle.name}${handle.desc}")
                    if (byCall != byHandle) wrong += "${member.text}: call $byCall, handle $byHandle"
                }
            }
        }

        assertEquals(emptyList(), wrong.take(10))
        assertTrue(replaced > 80, "only $replaced replaced")
    }

    private class Member(val handle: Handle, private val opcode: Int) {
        val text = "${handle.owner}.${handle.name}${handle.desc}"

        fun hold(mv: MethodVisitor) {
            mv.visitLdcInsn(handle)
            mv.visitInsn(Opcodes.POP)
            mv.visitInsn(Opcodes.RETURN)
        }

        fun call(mv: MethodVisitor) {
            if (opcode == Opcodes.INVOKESPECIAL) {
                mv.visitTypeInsn(Opcodes.NEW, handle.owner)
            } else if (opcode != Opcodes.INVOKESTATIC) {
                mv.visitInsn(Opcodes.ACONST_NULL)
            }
            for (type in Type.getArgumentTypes(handle.desc)) mv.visitInsn(ZEROS[type.sort] ?: Opcodes.ACONST_NULL)
            mv.visitMethodInsn(opcode, handle.owner, handle.name, handle.desc, handle.isInterface)
            val result = Type.getReturnType(handle.desc)
            if (result != Type.VOID_TYPE) mv.visitInsn(if (result.size == 2) Opcodes.POP2 else Opcodes.POP)
            mv.visitInsn(Opcodes.RETURN)
        }
    }

    private fun publicMembers(type: Class<*>): List<Member> {
        val members: List<Executable> = type.declaredMethods.filter { !it.isSynthetic }.toList<Executable>() +
            if (Modifier.isAbstract(type.modifiers)) emptyList() else type.declaredConstructors.toList<Executable>()
        return members.filter { Modifier.isPublic(it.modifiers) || Modifier.isProtected(it.modifiers) }.map { memberOf(it, type.isInterface) }
    }

    private fun memberOf(member: Executable, isInterface: Boolean): Member {
        val owner = Type.getInternalName(member.declaringClass)
        val isStatic = Modifier.isStatic(member.modifiers)
        return when {
            member is Constructor<*> ->
                Member(Handle(Opcodes.H_NEWINVOKESPECIAL, owner, "<init>", Type.getConstructorDescriptor(member), false), Opcodes.INVOKESPECIAL)
            isStatic -> Member(Handle(Opcodes.H_INVOKESTATIC, owner, member.name, Type.getMethodDescriptor(member as Method), isInterface), Opcodes.INVOKESTATIC)
            isInterface -> Member(Handle(Opcodes.H_INVOKEINTERFACE, owner, member.name, Type.getMethodDescriptor(member as Method), true), Opcodes.INVOKEINTERFACE)
            else -> Member(Handle(Opcodes.H_INVOKEVIRTUAL, owner, member.name, Type.getMethodDescriptor(member as Method), false), Opcodes.INVOKEVIRTUAL)
        }
    }

    /** Every public type of the JDK that is open to plugins, and the libraries whose calls are replaced. */
    private fun openTypes(): List<Class<*>> {
        val jdk = Files.walk(FileSystems.getFileSystem(URI("jrt:/")).getPath("/modules/java.base")).use { files ->
            files.map { it.toString().removePrefix("/modules/java.base/") }.filter { it.endsWith(".class") && it.startsWith("java") }
                .map { it.removeSuffix(".class").replace('/', '.') }.toList()
        }
        val guarded = GuardedMemberPolicy.allRedirects().keys.map { it.owner } + CallRewrites.all().keys.map { it.owner }
        val libraries = listOf("com.lagradost.nicehttp.Requests", "okhttp3.OkHttpClient", "androidx.compose.ui.input.key.KeyEvent")
        return (jdk.filter { PluginSecurityPolicy.isClassAllowed(it) } + guarded.map { it.replace('/', '.') } + libraries).distinct().sorted()
            .mapNotNull { runCatching { Class.forName(it, false, javaClass.classLoader) }.getOrNull() }
            .filter { Modifier.isPublic(it.modifiers) }
    }

    private fun node(bytes: ByteArray) = ClassNode().also { ClassReader(bytes).accept(it, 0) }

    private fun ClassNode.callsIn(method: String): List<String> {
        val body: MethodNode = assertNotNull(methods.singleOrNull { it.name == method }, "$name.$method")
        return body.instructions.filterIsInstance<MethodInsnNode>().map { "${it.owner}.${it.name}${it.desc}" }
    }

    private companion object {
        const val HANDLES = "com.example.handles"
        const val REFERENCES = "MethodReferences"
        const val MEMBERS_PER_CLASS = 500
        val ZEROS = mapOf(
            Type.BOOLEAN to Opcodes.ICONST_0, Type.CHAR to Opcodes.ICONST_0, Type.BYTE to Opcodes.ICONST_0, Type.SHORT to Opcodes.ICONST_0,
            Type.INT to Opcodes.ICONST_0, Type.FLOAT to Opcodes.FCONST_0, Type.LONG to Opcodes.LCONST_0, Type.DOUBLE to Opcodes.DCONST_0,
        )
    }
}
