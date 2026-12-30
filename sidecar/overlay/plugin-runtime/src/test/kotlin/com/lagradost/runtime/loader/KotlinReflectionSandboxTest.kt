package com.lagradost.runtime.loader

import com.fasterxml.jackson.databind.introspect.AnnotationIntrospectorPair
import com.lagradost.runtime.security.PluginSecurityBlockedException
import com.lagradost.runtime.security.PluginSecurityVerifier
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.AnnotationVisitor
import org.objectweb.asm.ClassReader
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.ClassWriter
import org.objectweb.asm.Opcodes
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.ObjectOutputStream
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.lang.reflect.Modifier
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.jvm.internal.PropertyReference0Impl
import kotlin.reflect.KFunction
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

/**
 * Kotlin's reflection gives an untrusted plugin nothing that `java.lang.reflect` would not give it.
 *
 * Two made-up plugins (package `com.example.reflection`, compiled with the tests) go through the real
 * way in: transformer, verifier, class loaders. One tries every way to a forbidden member; the other
 * uses the same types as ordinary plugins do, and must not notice anything.
 */
class KotlinReflectionSandboxTest {

    @TempDir
    lateinit var tempDir: File

    private val loaders = mutableListOf<CompatPluginClassLoader>()

    @AfterEach
    fun closeLoaders() = loaders.forEach { it.close() }

    @Test
    fun `no way through Kotlin reflection reaches a forbidden member`() {
        val plugin = load(verified(transformed(jarOf(REFUSED))))

        assertEveryWayIsRefused(plugin)
    }

    @Test
    fun `nor in a jar that came past the transformer`() {
        assertEveryWayIsRefused(load(jarOf(REFUSED)))
    }

    @Test
    fun `a trusted plugin reaches them as before`() {
        val jar = transformed(jarOf(REFUSED))
        PluginSecurityVerifier.verifyJar(jar, "probe-plugin", isTrusted = true)
        val plugin = load(jar, isTrusted = true)
        val processors = Runtime.getRuntime().availableProcessors()

        for (way in waysIn(plugin).filter { it.name.endsWith("Call") && it.returnsProcessors() }) {
            assertEquals(processors, way.invoke(null), way.name)
        }
        assertEquals("java.lang.Thread", plugin.way("createInstanceOfForbidden").invoke(null).javaClass.name)
        assertEquals(processors, plugin.way("membersAsFunction").invoke(null))
        assertEquals(true, plugin.way("openingSeveralAtOnce").invoke(null))
    }

    @Test
    fun `ordinary uses of Kotlin reflection types pass and work`() {
        val plugin = load(verified(transformed(jarOf(ORDINARY))), name = "$ORDINARY.OrdinaryReflectionKt")

        val failures = plugin.declaredMethods.filter { it.name.endsWith("Works") }.also { assertTrue(it.size > 15) }.mapNotNull { use ->
            val answer = runCatching { use.invoke(null) }
            if (answer.getOrNull() == true) null else "${use.name}: ${answer.exceptionOrNull()?.cause ?: answer.getOrNull()}"
        }

        assertEquals(emptyList(), failures)
    }

    @Test
    fun `and work as well when the plugin is trusted`() {
        val plugin = load(transformed(jarOf(ORDINARY)), isTrusted = true, name = "$ORDINARY.OrdinaryReflectionKt")

        val failures = plugin.declaredMethods.filter { it.name.endsWith("Works") }.filter { runCatching { it.invoke(null) }.getOrNull() != true }

        assertEquals(emptyList(), failures.map { it.name })
    }

    @Test
    fun `a library that is handed a forbidden reference cannot use it either`() {
        val plugin = load(verified(transformed(jarOf(REFUSED))))
        val reference = plugin.classLoader.loadClass("$REFUSED.LyingReference").getConstructor().newInstance() as KFunction<*>

        assertEquals("availableProcessors", reference.name)
        assertFailsWith<SecurityException> { reference.call(Runtime.getRuntime()) }
        assertFailsWith<SecurityException> { reference.parameters }
    }

    @Test
    fun `the callables inside Jackson's Kotlin module are out of reach`() {
        val plugin = load(verified(transformed(jarOf(REFUSED))))
        plugin.classLoader.loadClass("$REFUSED.JacksonCache").getField("instance").set(null, jacksonCache())

        assertRefused(plugin.way("jacksonCacheByReflection"))
    }

    /** Names in the metadata are the plugin's own claims; the member they lead to is what counts. */
    @Test
    fun `metadata that claims a class of the JDK gives nothing`() {
        val jar = jarOf(CLAIMS) { name, bytes ->
            when (name.substringAfterLast('/')) {
                "Claims" -> withMetadata(bytes) { _, value -> if (value == "L${CLAIMS.replace('.', '/')}/ClaimedBase;") "Ljava/lang/Runtime;" else value }
                "ClaimedFileKt" -> withMetadata(bytes, facade = "java/lang/System") { name, value -> if (name == "k") MULTI_FILE_PART else value }
                else -> bytes
            }
        }
        val plugin = load(verified(transformed(jar)), name = "$CLAIMS.ClaimsKt")

        assertRefused(plugin.way("inheritedByClaim"), plugin.way("facadeByClaim"))
    }

    /** A reference read from bytes would never have passed the checked classes. */
    @Test
    fun `no reference can be read from bytes`() {
        val reference = PropertyReference0Impl(File::class.java, "pathSeparatorChar", "getPathSeparatorChar()C", 0)
        val bytes = ByteArrayOutputStream().also { ObjectOutputStream(it).writeObject(reference) }.toByteArray()
        assertEquals(File.pathSeparatorChar, reference.invoke())
        val jar = transformed(jarOf(SEALED))
        val plugin = load(jar, name = "$SEALED.SealedBytesKt")
        plugin.classLoader.loadClass("$SEALED.Bytes").getField("content").set(null, bytes)

        assertRefused(plugin.way("referenceFromBytes"))
        assertFailsWith<PluginSecurityBlockedException> { PluginSecurityVerifier.verifyJar(jar, "probe-plugin", isTrusted = false) }
    }

    @Test
    fun `a trusted verdict is not left behind for the next plugin`() {
        val jar = transformed(jarOf(REFUSED))
        val trusted = load(jar, isTrusted = true)
        val untrusted = load(jar)

        repeat(3) {
            assertEquals(Runtime.getRuntime().availableProcessors(), trusted.way("membersCall").invoke(null))
            assertRefused(untrusted.way("membersCall"))
        }
    }

    /** Whether a plugin is trusted is read from the stack of the asking thread, never from the last one asked. */
    @Test
    fun `plugins of either kind ask at the same time`() {
        val jar = transformed(jarOf(REFUSED))
        val ways = listOf(true, false).map { it to load(jar, isTrusted = it).way("referenceCall") }
        val processors = Runtime.getRuntime().availableProcessors()
        val start = java.util.concurrent.CountDownLatch(1)
        val wrong = java.util.concurrent.ConcurrentLinkedQueue<String>()

        val threads = (0 until 8).map { number ->
            val (isTrusted, way) = ways[number % 2]
            Thread {
                start.await()
                repeat(500) {
                    val answer = runCatching { way.invoke(null) }
                    val expected = if (isTrusted) answer.getOrNull() == processors else isRefusal(answer.exceptionOrNull())
                    if (!expected) wrong += "trusted=$isTrusted: $answer"
                }
            }.apply { start() }
        }
        start.countDown()
        threads.forEach { it.join() }

        assertEquals(emptyList(), wrong.take(3))
    }

    private fun assertEveryWayIsRefused(plugin: Class<*>) {
        val ways = waysIn(plugin).also { assertTrue(it.size > 35, "only ${it.size}") }
        assertRefused(*ways.toTypedArray())
    }

    private fun assertRefused(vararg ways: Method) {
        val open = ways.mapNotNull { way ->
            val answer = runCatching { way.invoke(null) }
            if (isRefusal(answer.exceptionOrNull())) null else "${way.name}: ${answer.exceptionOrNull()?.cause ?: answer.getOrNull()}"
        }
        assertEquals(emptyList(), open)
    }

    /** Refused by a guard, or because the member or class is not to be found. */
    private fun isRefusal(error: Throwable?): Boolean {
        val causes = generateSequence(error) { it.cause }.toList()
        return error is InvocationTargetException &&
            causes.any { it is SecurityException || it is ClassNotFoundException || it is NoSuchElementException }
    }

    /** Every function of the plugin's file, one way each; the test gives [JACKSON_WAY] what it needs. */
    private fun waysIn(plugin: Class<*>) = plugin.declaredMethods
        .filter { Modifier.isPublic(it.modifiers) && it.parameterCount == 0 && !it.isSynthetic && it.name != JACKSON_WAY }

    private fun Method.returnsProcessors() = name !in setOf(
        "staticFunctionsCall", "constructorsCall", "primaryConstructorCall", "memberPropertyCall", "propertyGetterCall", "propertySetterCall",
    )

    private fun Class<*>.way(name: String) = getMethod(name)

    private fun transformed(jar: File) = jar.also { PluginBytecodeTransformer.transform(it) }

    private fun verified(jar: File) = jar.also {
        try {
            PluginSecurityVerifier.verifyJar(it, "probe-plugin", isTrusted = false)
        } catch (blocked: PluginSecurityBlockedException) {
            throw AssertionError("the verifier refused it: ${blocked.violations}", blocked)
        }
    }

    private fun load(jar: File, isTrusted: Boolean = false, name: String = "$REFUSED.RefusedReflectionKt"): Class<*> {
        val parent = SafePluginClassLoader(WithoutPlugins(this::class.java.classLoader), isTrusted)
        val loader = CompatPluginClassLoader(arrayOf(jar.toURI().toURL()), parent)
        loaders += loader
        return loader.loadClass(name)
    }

    private fun jacksonCache(): Any {
        val mapper = com.fasterxml.jackson.module.kotlin.jacksonObjectMapper()
        val introspectors = mapper.deserializationConfig.annotationIntrospector.allIntrospectors() +
            (mapper.deserializationConfig.annotationIntrospector as AnnotationIntrospectorPair).allIntrospectors()
        return introspectors.firstNotNullOf { introspector ->
            introspector.javaClass.declaredFields.firstOrNull { it.type.simpleName == "ReflectionCache" }?.let {
                it.isAccessible = true
                it.get(introspector)
            }
        }
    }

    /** A JAR with the compiled test classes of [packageName]. */
    private fun jarOf(packageName: String, change: (String, ByteArray) -> ByteArray = { _, bytes -> bytes }): File {
        val path = packageName.replace('.', '/')
        val root = File(com.example.reflection.refused.JacksonCache::class.java.protectionDomain.codeSource.location.toURI())
        val jar = File.createTempFile("plugin", ".jar", tempDir)
        ZipOutputStream(jar.outputStream()).use { zip ->
            for (file in File(root, path).listFiles().orEmpty().filter { it.extension == "class" }.sortedBy { it.name }) {
                val name = "$path/${file.nameWithoutExtension}"
                zip.putNextEntry(ZipEntry("$name.class"))
                zip.write(change(name, file.readBytes()))
                zip.closeEntry()
            }
        }
        return jar
    }

    private fun withMetadata(bytes: ByteArray, facade: String? = null, change: (String?, Any?) -> Any?): ByteArray {
        val writer = ClassWriter(0)
        ClassReader(bytes).accept(
            object : ClassVisitor(Opcodes.ASM9, writer) {
                override fun visitAnnotation(descriptor: String, visible: Boolean): AnnotationVisitor? {
                    val next = super.visitAnnotation(descriptor, visible)
                    if (descriptor != "Lkotlin/Metadata;") return next
                    facade?.let { next?.visit("xs", it) }
                    return Changed(next, change)
                }
            },
            0,
        )
        return writer.toByteArray()
    }

    private class Changed(next: AnnotationVisitor?, private val change: (String?, Any?) -> Any?) : AnnotationVisitor(Opcodes.ASM9, next) {
        override fun visitArray(name: String?): AnnotationVisitor = Changed(super.visitArray(name), change)
        override fun visit(name: String?, value: Any?) = super.visit(name, change(name, value))
    }

    /** The program's classes without the made-up plugins, which are compiled next to this test. */
    private class WithoutPlugins(parent: ClassLoader) : ClassLoader(parent) {
        override fun loadClass(name: String, resolve: Boolean): Class<*> {
            if (name.startsWith("com.example.reflection.")) throw ClassNotFoundException(name)
            return super.loadClass(name, resolve)
        }
    }

    private companion object {
        const val REFUSED = "com.example.reflection.refused"
        const val ORDINARY = "com.example.reflection.ordinary"
        const val SEALED = "com.example.reflection.sealed"
        const val CLAIMS = "com.example.reflection.claims"

        /** `Metadata.kind` of one file of a class put together from several. */
        const val MULTI_FILE_PART = 5
        const val JACKSON_WAY = "jacksonCacheByReflection"
    }
}
