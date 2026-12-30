package com.lagradost.runtime.loader

import com.lagradost.runtime.loader.stubs.ReflectionStub
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule
import com.lagradost.runtime.security.JavaReflectionPolicy
import com.lagradost.runtime.security.KotlinReflectionPolicy
import com.lagradost.runtime.security.PluginSecurityVerifier
import com.lagradost.runtime.testsupport.SyntheticClass
import com.lagradost.runtime.testsupport.SyntheticJar
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.ConstantDynamic
import org.objectweb.asm.Handle
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import java.io.File
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/**
 * Reflection in bytecode as no compiler would write it: every guarded member called directly, behind
 * method handles, with a wrong kind of call, from a JAR with classes of the same names, and in
 * classes that extend Kotlin's. Each must be rewritten, or refused by the verifier and by the loader.
 */
class ReflectionBytecodeTest {

    @TempDir
    lateinit var tempDir: File

    private val loaders = mutableListOf<CompatPluginClassLoader>()

    @AfterEach
    fun closeLoaders() = loaders.forEach { it.close() }

    @Test
    fun `every guarded member is rewritten and none is left`() {
        val redirects = KotlinReflectionPolicy.allRedirects() + JavaReflectionPolicy.allRedirects()
        val jar = SyntheticJar.write(tempDir, "every", probe { redirects.entries.forEachIndexed { index, (ref, rule) -> calls("use$index", ref, opcodeOf(rule)) } })

        assertEquals(redirects.size, findings(jar).size, "the verifier names each that is not rewritten")
        PluginBytecodeTransformer.transform(jar)

        assertEquals(emptyList(), findings(jar))
        assertEquals(redirects.size, SyntheticJar.calls(jar).count { it.startsWith("com/lagradost/runtime/loader/stubs/") })
        load(jar).declaredMethods
    }

    @Test
    fun `a call of the wrong kind is refused`() {
        val wrong = SyntheticJar.write(
            tempDir,
            "wrong",
            probe { calls("use", MemberRef("kotlin/reflect/KCallable", "call", CALL), Opcodes.INVOKEVIRTUAL) },
            // The JAR brings a class of that name; the loader takes the real one all the same.
            SyntheticClass("kotlin/reflect/KCallable").method("call", CALL, Opcodes.ACC_PUBLIC) { visitInsn(Opcodes.ACONST_NULL); visitInsn(Opcodes.ARETURN) },
        )

        assertRefused(wrong, "kotlin.reflect.KCallable.call")
    }

    @Test
    fun `members of the library's own classes are refused`() {
        val members = listOf(
            MemberRef("kotlin/jvm/internal/FunctionReferenceImpl", "call", CALL),
            MemberRef("kotlin/jvm/internal/CallableReference", "compute", "()Lkotlin/reflect/KCallable;"),
            MemberRef("kotlin/jvm/internal/ClassReference", "getMembers", "()Ljava/util/Collection;"),
            MemberRef("kotlin/jvm/internal/ReflectionFactory", "function", "(Lkotlin/jvm/internal/FunctionReference;)Lkotlin/reflect/KFunction;"),
            MemberRef("kotlin/reflect/jvm/internal/UtilKt", "asReflectCallable", "(Ljava/lang/Object;)Lkotlin/reflect/jvm/internal/ReflectKCallable;"),
        )
        for ((index, ref) in members.withIndex()) {
            val opcode = if (ref.owner.endsWith("Kt")) Opcodes.INVOKESTATIC else Opcodes.INVOKEVIRTUAL
            assertRefused(SyntheticJar.write(tempDir, "own$index", probe { calls("use", ref, opcode) }), ref.owner.replace('/', '.'))
        }
    }

    @Test
    fun `method handles to guarded members go to the guard wherever they stand`() {
        val targets = listOf(
            Handle(Opcodes.H_INVOKEINTERFACE, "kotlin/reflect/KCallable", "call", CALL, true),
            Handle(Opcodes.H_INVOKEINTERFACE, "kotlin/reflect/KClass", "getMembers", "()Ljava/util/Collection;", true),
            Handle(Opcodes.H_INVOKESTATIC, "kotlin/reflect/full/KClasses", "createInstance", "(Lkotlin/reflect/KClass;)Ljava/lang/Object;", false),
            Handle(Opcodes.H_INVOKEVIRTUAL, "java/lang/reflect/Method", "invoke", "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;", false),
            Handle(Opcodes.H_INVOKEVIRTUAL, "java/lang/reflect/Field", "getInt", "(Ljava/lang/Object;)I", false),
            Handle(Opcodes.H_INVOKEVIRTUAL, "java/lang/Runtime", "exec", "(Ljava/lang/String;)Ljava/lang/Process;", false),
            Handle(Opcodes.H_NEWINVOKESPECIAL, "java/io/FileInputStream", "<init>", "(Ljava/lang/String;)V", false),
        )
        for (target in targets) for ((place, jar) in placesOf(target)) {
            val name = "$place ${target.owner}.${target.name}"
            assertTrue(findings(jar).any { target.owner.replace('/', '.') in it }, "the verifier passed $name: ${findings(jar)}")
            load(jar.copyTo(File(tempDir, "raw-${jar.name}"))) // The same for a jar that came past the transformer.

            PluginBytecodeTransformer.transform(jar)

            assertEquals(emptyList(), findings(jar), name)
            assertFalse(target in handlesIn(jar), "$name still points at the member")
            load(jar)
        }
    }

    @Test
    fun `and are refused where no guard takes the member's place`() {
        val targets = listOf(
            Handle(Opcodes.H_NEWINVOKESPECIAL, "kotlin/jvm/internal/PropertyReference1Impl", "<init>", "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V", false),
            Handle(Opcodes.H_INVOKEVIRTUAL, "java/net/URLConnection", "getPermission", "()Ljava/security/Permission;", false),
        )
        for (target in targets) for ((place, jar) in placesOf(target)) {
            assertRefused(jar, "${target.owner.replace('/', '.')}.${target.name}", "$place ${target.owner}.${target.name}")
        }
    }

    /** One jar for each way a class can hold [target]. */
    private fun placesOf(target: Handle): Map<String, File> {
        val dynamic = ConstantDynamic("made", "Ljava/lang/Object;", OWN_BOOTSTRAP, target)
        val places: Map<String, MethodVisitor.() -> Unit> = mapOf(
            "constant" to { visitLdcInsn(target) },
            "lambda" to { visitInvokeDynamicInsn("apply", "()Ljava/util/function/Function;", METAFACTORY, ANY_TO_ANY, target, ANY_TO_ANY) },
            "dynamic" to { visitLdcInsn(dynamic) },
            "nested" to { visitLdcInsn(ConstantDynamic("outer", "Ljava/lang/Object;", OWN_BOOTSTRAP, dynamic)) },
            "argument" to { visitInvokeDynamicInsn("apply", "()Ljava/lang/Object;", OWN_BOOTSTRAP, dynamic) },
        )
        return places.mapValues { (place, instruction) ->
            SyntheticJar.write(tempDir, place + target.hashCode(), probe { method("use", "()Ljava/lang/Object;") { instruction(); visitInsn(Opcodes.ARETURN) } })
        }
    }

    private fun handlesIn(jar: File): List<Handle> = java.util.zip.ZipFile(jar).use { zip ->
        val node = org.objectweb.asm.tree.ClassNode()
        org.objectweb.asm.ClassReader(zip.getInputStream(zip.getEntry("$PROBE.class")).readBytes()).accept(node, 0)
        node.methods.flatMap { it.instructions }.flatMap {
            when (it) {
                is org.objectweb.asm.tree.LdcInsnNode -> listOf(it.cst)
                is org.objectweb.asm.tree.InvokeDynamicInsnNode -> it.bsmArgs.toList() + it.bsm
                else -> emptyList()
            }
        }.flatMap { com.lagradost.runtime.security.GuardedMemberPolicy.handlesIn(it) }
    }

    @Test
    fun `method handles to anything else stay`() {
        val open = listOf(
            Handle(Opcodes.H_INVOKEINTERFACE, "kotlin/reflect/KProperty", "getName", "()Ljava/lang/String;", true),
            Handle(Opcodes.H_INVOKEVIRTUAL, "java/lang/String", "length", "()I", false),
            Handle(Opcodes.H_INVOKEVIRTUAL, "java/lang/reflect/Method", "getName", "()Ljava/lang/String;", false),
            Handle(Opcodes.H_INVOKESTATIC, PROBE, "own", "()V", false),
        )
        val jar = SyntheticJar.write(tempDir, "open", probe {
            for ((index, target) in open.withIndex()) method("use$index", "()Ljava/lang/Object;") { visitLdcInsn(target); visitInsn(Opcodes.ARETURN) }
        })
        PluginBytecodeTransformer.transform(jar)

        assertEquals(emptyList(), findings(jar))
        load(jar).declaredMethods
    }

    @Test
    fun `references get the checked classes where they are made and nowhere else`() {
        val original = "kotlin/jvm/internal/PropertyReference1Impl"
        val checked = "com/lagradost/runtime/loader/stubs/CheckedReferences\$PropertyReference1Impl"
        val constructor = "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V"
        val jar = SyntheticJar.write(tempDir, "references", probe {
            method("made", "()L$original;") {
                visitTypeInsn(Opcodes.NEW, original)
                visitInsn(Opcodes.DUP)
                visitLdcInsn(Type.getObjectType(PROBE))
                visitLdcInsn("title")
                visitLdcInsn("getTitle()Ljava/lang/String;")
                visitInsn(Opcodes.ICONST_0)
                visitMethodInsn(Opcodes.INVOKESPECIAL, original, "<init>", constructor, false)
                visitTypeInsn(Opcodes.CHECKCAST, original)
                visitInsn(Opcodes.ARETURN)
            }
        })
        PluginBytecodeTransformer.transform(jar)
        val once = SyntheticJar.calls(jar)
        PluginBytecodeTransformer.transform(jar)

        assertEquals(listOf("$checked.<init> $constructor"), once)
        assertEquals(once, SyntheticJar.calls(jar), "a second run changes nothing")
        assertEquals(emptyList(), findings(jar))
        val made = load(jar).getMethod("made").invoke(null) as kotlin.reflect.KProperty1<*, *>
        assertEquals("title", made.name)
        assertEquals(checked.replace('/', '.'), made.javaClass.name)
    }

    @Test
    fun `a class cannot put itself in the place of a checked reference`() {
        val lookup = "()Lkotlin/reflect/KCallable;"
        val overrides = SyntheticClass(PROBE, superName = "kotlin/jvm/internal/FunctionReference")
            .method("computeReflected", lookup, Opcodes.ACC_PROTECTED) { visitInsn(Opcodes.ACONST_NULL); visitInsn(Opcodes.ARETURN) }
        val jar = SyntheticJar.write(tempDir, "overrides", overrides).also { PluginBytecodeTransformer.transform(it) }
        assertFailsWith<LinkageError> { load(jar).declaredMethods }

        for (base in listOf("CallableReference", "PropertyReference", "MutablePropertyReference")) {
            val owner = "kotlin/jvm/internal/$base"
            val extends = SyntheticClass(PROBE, superName = owner).method("<init>", "()V", Opcodes.ACC_PUBLIC) {
                visitVarInsn(Opcodes.ALOAD, 0)
                visitMethodInsn(Opcodes.INVOKESPECIAL, owner, "<init>", "()V", false)
                visitInsn(Opcodes.RETURN)
            }
            assertRefused(SyntheticJar.write(tempDir, base, extends), "kotlin.jvm.internal.$base.<init>")
        }
    }

    /** The answers are remembered per class; plugins' classes of the same name are different classes. */
    @Test
    fun `every thread gets the same answer about a class`() {
        val own = (0 until 20).map { load(SyntheticJar.write(tempDir, "answers$it", probe { })) }
        val expected = own.associateWith { true } + mapOf(
            Runtime::class.java to false,
            Array<Runtime>::class.java to false,
            String::class.java to true,
            Int::class.javaPrimitiveType!! to true,
            java.net.InetAddress::class.java to false,
        )
        val start = java.util.concurrent.CountDownLatch(1)
        val wrong = java.util.concurrent.ConcurrentLinkedQueue<String>()
        val threads = (0 until 8).map {
            Thread {
                start.await()
                repeat(500) {
                    for ((type, answer) in expected) if (ReflectionStub.isReflectionAllowed(type, "any") != answer) wrong += type.name
                }
            }.apply { start() }
        }
        start.countDown()
        threads.forEach { it.join() }

        assertEquals(emptyList(), wrong.toList())
    }

    @Test
    fun `an untrusted plugin is known from the moment it has a class loader`() {
        val start = java.util.concurrent.CountDownLatch(1)
        val wrong = java.util.concurrent.ConcurrentLinkedQueue<String>()
        val threads = (0 until 8).map {
            Thread {
                start.await()
                repeat(200) {
                    CompatPluginClassLoader(emptyArray(), SafePluginClassLoader(javaClass.classLoader)).close()
                    if (PluginTrust.callerIsTrusted()) wrong += "trusted without a plugin on the stack"
                }
            }.apply { start() }
        }
        start.countDown()
        threads.forEach { it.join() }

        assertEquals(emptyList(), wrong.toList())
    }

    private fun assertRefused(jar: File, about: String, what: String = about) {
        PluginBytecodeTransformer.transform(jar)
        assertTrue(findings(jar).any { about in it }, "the verifier passed $what: ${findings(jar)}")
        assertFailsWith<SecurityException>("the loader took $what") { load(jar) }
        // Trusted plugins are not looked at.
        assertFalse(runCatching { load(jar, isTrusted = true) }.exceptionOrNull() is SecurityException, "refused although trusted: $what")
    }

    private fun findings(jar: File) = PluginSecurityVerifier.collectFindings(jar, "probe-plugin").violations

    private fun load(jar: File, isTrusted: Boolean = false): Class<*> {
        val loader = CompatPluginClassLoader(arrayOf(jar.toURI().toURL()), SafePluginClassLoader(this::class.java.classLoader, isTrusted))
        loaders += loader
        return loader.loadClass(PROBE.replace('/', '.'))
    }

    private fun probe(body: SyntheticClass.() -> Unit) = SyntheticClass(PROBE).apply {
        body()
        method("own", "()V") { visitInsn(Opcodes.RETURN) }
    }

    /** A method that passes its parameters on to [ref], as a compiler would call it. */
    private fun SyntheticClass.calls(name: String, ref: MemberRef, opcode: Int) {
        val receiver = if (opcode == Opcodes.INVOKESTATIC) emptyList() else listOf(Type.getObjectType(ref.owner))
        val parameters = receiver + Type.getArgumentTypes(ref.descriptor)
        val result = Type.getReturnType(ref.descriptor)
        method(name, Type.getMethodDescriptor(result, *parameters.toTypedArray())) {
            var slot = 0
            for (parameter in parameters) {
                visitVarInsn(parameter.getOpcode(Opcodes.ILOAD), slot)
                slot += parameter.size
            }
            visitMethodInsn(opcode, ref.owner, ref.name, ref.descriptor, opcode == Opcodes.INVOKEINTERFACE)
            visitInsn(result.getOpcode(Opcodes.IRETURN))
        }
    }

    private fun opcodeOf(rule: MemberRule.Redirect) = when {
        rule.onInterface -> Opcodes.INVOKEINTERFACE
        rule.instance -> Opcodes.INVOKEVIRTUAL
        else -> Opcodes.INVOKESTATIC
    }

    private companion object {
        const val PROBE = "com/example/bytecode/Probe"
        const val CALL = "([Ljava/lang/Object;)Ljava/lang/Object;"
        val ANY_TO_ANY: Type = Type.getMethodType("(Ljava/lang/Object;)Ljava/lang/Object;")
        val OWN_BOOTSTRAP = Handle(Opcodes.H_INVOKESTATIC, PROBE, "own", "()V", false)
        val METAFACTORY = Handle(
            Opcodes.H_INVOKESTATIC,
            "java/lang/invoke/LambdaMetafactory",
            "metafactory",
            "(Ljava/lang/invoke/MethodHandles\$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;",
            false,
        )
    }
}
