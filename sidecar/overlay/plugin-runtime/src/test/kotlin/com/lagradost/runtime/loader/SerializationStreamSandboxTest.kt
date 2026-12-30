package com.lagradost.runtime.loader

import com.lagradost.runtime.security.PluginSecurityBlockedException
import com.lagradost.runtime.security.PluginSecurityVerifier
import com.lagradost.runtime.testsupport.SyntheticClass
import com.lagradost.runtime.testsupport.SyntheticJar
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.Handle
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.ObjectOutputStream
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/**
 * Reading serialized objects is a way to run code, so an untrusted plugin must not get hold of an
 * `ObjectInputStream` (nor an `ObjectOutputStream`), even though the loader words that refusal as "no
 * such class". The ways here are tried against the verifier and, as if the verifier had missed them,
 * against [CompatPluginClassLoader] over [SafePluginClassLoader]. The tests ask *that* a way is refused, not
 * with which error, so they hold for a loader that raises security errors as well.
 */
class SerializationStreamSandboxTest {

    @TempDir
    lateinit var tempDir: File

    private val loaders = mutableListOf<CompatPluginClassLoader>()

    @AfterEach
    fun closeLoaders() {
        loaders.forEach { it.close() }
    }

    @Test
    fun `creating one and reading from it is refused`() {
        val jar = transformed("creates", SyntheticClass(PROBE).method("read", READ_BYTES) { readObjectFrom(INPUT) })

        assertBlocked(jar, "java.io.ObjectInputStream")
        assertRefusedAtRunTime { load(jar).call("read", serialized("text")) }
    }

    @Test
    fun `writing with one is refused`() {
        val writes = SyntheticClass(PROBE).method("write", "()V") {
            visitTypeInsn(Opcodes.NEW, OUTPUT)
            visitInsn(Opcodes.DUP)
            newObject("java/io/ByteArrayOutputStream")
            visitMethodInsn(Opcodes.INVOKESPECIAL, OUTPUT, "<init>", "(Ljava/io/OutputStream;)V", false)
            visitInsn(Opcodes.POP)
            visitInsn(Opcodes.RETURN)
        }
        val jar = transformed("writes", writes)

        assertBlocked(jar, "java.io.ObjectOutputStream")
        assertRefusedAtRunTime { load(jar).call("write") }
    }

    @Test
    fun `a subclass is refused, with a constructor and without one`() {
        val withConstructor = SyntheticClass(PROBE, superName = INPUT).method("<init>", "()V", Opcodes.ACC_PUBLIC) {
            visitVarInsn(Opcodes.ALOAD, 0)
            visitMethodInsn(Opcodes.INVOKESPECIAL, INPUT, "<init>", "()V", false)
            visitInsn(Opcodes.RETURN)
        }
        val jar = transformed("subclass", withConstructor)
        assertBlocked(jar, "java.io.ObjectInputStream")
        assertRefusedAtRunTime { load(jar) }

        val bare = transformed("bare", SyntheticClass(PROBE, superName = INPUT))
        assertRefusedAtRunTime { load(bare) }
    }

    @Test
    fun `asking for the class by name finds nothing`() {
        val byName = SyntheticClass(PROBE).method("find", "()Ljava/lang/Object;") {
            visitLdcInsn("java.io.ObjectInputStream")
            visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Class", "forName", "(Ljava/lang/String;)Ljava/lang/Class;", false)
            visitInsn(Opcodes.ARETURN)
        }
        val literal = SyntheticClass(PROBE).method("find", "()Ljava/lang/Object;") {
            visitLdcInsn(Type.getObjectType(INPUT))
            visitInsn(Opcodes.ARETURN)
        }

        assertRefusedAtRunTime { load(transformed("byname", byName)).call("find") }
        val literalJar = transformed("literal", literal)
        assertBlocked(literalJar, "java.io.ObjectInputStream")
        assertRefusedAtRunTime { load(literalJar).call("find") }
    }

    @Test
    fun `the type found in a JDK signature cannot be created through java lang reflect`() {
        // ArrayList's own class loader names the type, so the plugin's loader is never asked.
        val hook = ArrayList::class.java.declaredMethods.single { it.name == "readObject" }
        val constructor = hook.parameterTypes.single().getConstructor(java.io.InputStream::class.java)
        val reflects = SyntheticClass(PROBE).method("create", "(Ljava/lang/reflect/Constructor;[Ljava/lang/Object;)Ljava/lang/Object;") {
            visitVarInsn(Opcodes.ALOAD, 0)
            visitVarInsn(Opcodes.ALOAD, 1)
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, "java/lang/reflect/Constructor", "newInstance", "([Ljava/lang/Object;)Ljava/lang/Object;", false)
            visitInsn(Opcodes.ARETURN)
        }

        val probe = load(verified(transformed("reflects", reflects)))

        assertRefusedAtRunTime { probe.call("create", constructor, arrayOf<Any?>(serialized("text").inputStream())) }
    }

    @Test
    fun `a method handle and a lambda to it are refused`() {
        val read = Handle(Opcodes.H_INVOKEVIRTUAL, INPUT, "readObject", "()Ljava/lang/Object;", false)
        val handle = SyntheticClass(PROBE).method("handle", "()Ljava/lang/Object;") {
            visitLdcInsn(read)
            visitInsn(Opcodes.ARETURN)
        }
        val lambda = SyntheticClass(PROBE).method("handle", "()Ljava/lang/Object;") {
            visitInvokeDynamicInsn("apply", "()Ljava/util/function/Function;", METAFACTORY, ANY_TO_ANY, read, Type.getType("(L$INPUT;)Ljava/lang/Object;"))
            visitInsn(Opcodes.ARETURN)
        }

        for ((name, probe) in mapOf("handle" to handle, "lambda" to lambda)) {
            val jar = transformed(name, probe)
            assertBlocked(jar, "java.io.ObjectInputStream")
            assertRefusedAtRunTime { load(jar).call("handle") }
        }
    }

    @Test
    fun `a serialized lambda is refused`() {
        // What javac adds to a class with a serializable lambda; only an ObjectInputStream calls it.
        val restores = SyntheticClass(PROBE).method("\$deserializeLambda\$", "(L$SERIALIZED_LAMBDA;)Ljava/lang/Object;") {
            visitVarInsn(Opcodes.ALOAD, 0)
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, SERIALIZED_LAMBDA, "getImplMethodName", "()Ljava/lang/String;", false)
            visitInsn(Opcodes.ARETURN)
        }
        val jar = transformed("serializedlambda", restores)

        assertBlocked(jar, "java.lang.invoke.SerializedLambda")
        assertRefusedAtRunTime(about = "java.lang.invoke.SerializedLambda") { load(jar).declaredMethods }
    }

    @Test
    fun `a class that only names it in a hook loads, but gets neither the type nor a use of it`() {
        val named = SyntheticClass(PROBE)
            .method("readObject", "(L$INPUT;)V", Opcodes.ACC_PRIVATE) { visitInsn(Opcodes.RETURN) }
            .method("answer", "()Ljava/lang/Object;") {
                visitLdcInsn("fine")
                visitInsn(Opcodes.ARETURN)
            }
        val probe = load(verified(transformed("named", named)))
        assertEquals("fine", probe.getMethodWithoutListing("answer").invokeWithArguments())
        assertRefusedAtRunTime { probe.declaredMethods }

        val used = SyntheticClass(PROBE).method("readObject", "(L$INPUT;)V") {
            visitVarInsn(Opcodes.ALOAD, 0)
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, INPUT, "defaultReadObject", "()V", false)
            visitInsn(Opcodes.RETURN)
        }
        assertBlocked(transformed("used", used), "java.io.ObjectInputStream")
    }

    @Test
    fun `a plugin cannot bring its own class of that name`() {
        // The verifier takes it for a class of the plugin; the JVM lets nobody define a `java.` class.
        val own = SyntheticClass(INPUT)
        val reads = SyntheticClass(PROBE).method("read", "()Ljava/lang/Object;") {
            visitLdcInsn(Type.getObjectType(INPUT))
            visitInsn(Opcodes.ARETURN)
        }
        val probe = load(verified(transformed("own", own, reads)))

        assertRefusedAtRunTime(about = "java.io") { probe.call("read") }
        assertRefusedAtRunTime(about = "java.io") { Class.forName("java.io.ObjectInputStream", false, probe.classLoader) }
    }

    @Test
    fun `a trusted plugin may still use it`() {
        val jar = transformed("trusted", SyntheticClass(PROBE).method("read", READ_BYTES) { readObjectFrom(INPUT) })

        PluginSecurityVerifier.verifyJar(jar, "probe-plugin", isTrusted = true)

        assertEquals("text", load(jar, isTrusted = true).call("read", serialized("text")))
    }

    private fun transformed(name: String, vararg classes: SyntheticClass): File =
        SyntheticJar.write(tempDir, name, *classes).also { PluginBytecodeTransformer.transform(it) }

    private fun verified(jar: File): File =
        jar.also { PluginSecurityVerifier.verifyJar(it, "probe-plugin", isTrusted = false) }

    private fun load(jar: File, isTrusted: Boolean = false): Class<*> {
        val parent = SafePluginClassLoader(this::class.java.classLoader, isTrusted)
        val loader = CompatPluginClassLoader(arrayOf(jar.toURI().toURL()), parent)
        loaders += loader
        return loader.loadClass(PROBE.replace('/', '.'))
    }

    private fun Class<*>.call(name: String, vararg args: Any?): Any? =
        methods.single { it.name == name }.invoke(null, *args)

    /** Finds a method without the JVM reading the signatures of the others, as `getMethods` does. */
    private fun Class<*>.getMethodWithoutListing(name: String) = java.lang.invoke.MethodHandles.lookup()
        .findStatic(this, name, java.lang.invoke.MethodType.methodType(Any::class.java))

    private fun assertBlocked(jar: File, className: String) {
        val blocked = assertFailsWith<PluginSecurityBlockedException> {
            PluginSecurityVerifier.verifyJar(jar, "probe-plugin", isTrusted = false)
        }
        assertTrue(blocked.violations.any { className in it }, blocked.violations.toString())
    }

    /**
     * Refused by the loader (security error, or a class that does not exist), by the JVM or by a
     * reflection guard, in words that name [about].
     */
    private fun assertRefusedAtRunTime(about: String = "java.io.Object", use: () -> Any?) {
        val outcome = runCatching(use)
        val failure = assertNotNull(outcome.exceptionOrNull(), "expected a refusal, got ${outcome.getOrNull()}")
        val refused = generateSequence(failure) { it.cause }.any { reason ->
            (reason is SecurityException || reason is ClassNotFoundException || reason is NoClassDefFoundError) &&
                about in reason.message.orEmpty().replace('/', '.')
        }
        assertTrue(refused, "not a refusal: ${failure.stackTraceToString()}")
    }

    private fun serialized(value: Any): ByteArray {
        val bytes = ByteArrayOutputStream()
        ObjectOutputStream(bytes).use { it.writeObject(value) }
        return bytes.toByteArray()
    }

    private fun MethodVisitor.newObject(type: String) {
        visitTypeInsn(Opcodes.NEW, type)
        visitInsn(Opcodes.DUP)
        visitMethodInsn(Opcodes.INVOKESPECIAL, type, "<init>", "()V", false)
    }

    /** `return new <stream>(new ByteArrayInputStream(bytes)).readObject()`. */
    private fun MethodVisitor.readObjectFrom(stream: String) {
        visitTypeInsn(Opcodes.NEW, stream)
        visitInsn(Opcodes.DUP)
        visitTypeInsn(Opcodes.NEW, "java/io/ByteArrayInputStream")
        visitInsn(Opcodes.DUP)
        visitVarInsn(Opcodes.ALOAD, 0)
        visitMethodInsn(Opcodes.INVOKESPECIAL, "java/io/ByteArrayInputStream", "<init>", "([B)V", false)
        visitMethodInsn(Opcodes.INVOKESPECIAL, stream, "<init>", "(Ljava/io/InputStream;)V", false)
        visitMethodInsn(Opcodes.INVOKEVIRTUAL, stream, "readObject", "()Ljava/lang/Object;", false)
        visitInsn(Opcodes.ARETURN)
    }

    private companion object {
        const val PROBE = "com/example/archive/ExampleArchive"
        const val INPUT = "java/io/ObjectInputStream"
        const val OUTPUT = "java/io/ObjectOutputStream"
        const val SERIALIZED_LAMBDA = "java/lang/invoke/SerializedLambda"
        const val READ_BYTES = "([B)Ljava/lang/Object;"
        val ANY_TO_ANY: Type = Type.getType("(Ljava/lang/Object;)Ljava/lang/Object;")
        val METAFACTORY = Handle(
            Opcodes.H_INVOKESTATIC,
            "java/lang/invoke/LambdaMetafactory",
            "metafactory",
            "(Ljava/lang/invoke/MethodHandles\$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;" +
                "Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)" +
                "Ljava/lang/invoke/CallSite;",
            false,
        )
    }
}
