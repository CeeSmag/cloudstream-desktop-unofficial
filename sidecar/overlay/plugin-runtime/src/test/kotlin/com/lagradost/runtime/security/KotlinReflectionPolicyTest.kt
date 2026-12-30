package com.lagradost.runtime.security

import com.lagradost.runtime.loader.CompatPluginClassLoader
import com.lagradost.runtime.loader.SafePluginClassLoader
import com.lagradost.runtime.loader.stubs.KotlinReflectionStub
import com.lagradost.runtime.loader.stubs.ReflectionStub
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule
import org.junit.jupiter.api.Test
import org.objectweb.asm.ClassReader
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import org.objectweb.asm.tree.ClassNode
import java.io.File
import java.lang.reflect.Modifier
import java.util.zip.ZipFile
import kotlin.reflect.KCallable
import kotlin.reflect.KClass
import kotlin.reflect.KDeclarationContainer
import kotlin.reflect.KProperty
import kotlin.reflect.KVisibility
import kotlin.reflect.full.memberProperties
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/**
 * Drift guards for [KotlinReflectionPolicy]: the table must match the Kotlin version that ships. A
 * type or member that a newer one adds is denied and fails [everyMemberOfKotlinReflectionIsReviewed].
 */
class KotlinReflectionPolicyTest {

    /**
     * Reviewed and denied on purpose, as `Owner.name`. They make or resolve callables, or belong to
     * the library's own inside; `*` stands for every member of the type.
     */
    private val reviewedDenied = setOf(
        // Makes references that nobody checks, or resolves them.
        "kotlin/jvm/internal/ReflectionFactory.*",
        "kotlin/jvm/internal/Reflection.<init>",
        "kotlin/jvm/internal/ClassReference.<init>",
        "kotlin/jvm/internal/PackageReference.<init>",
        "kotlin/jvm/internal/CallableReference.<init>",
        "kotlin/jvm/internal/PropertyReference.<init>",
        "kotlin/jvm/internal/MutablePropertyReference.<init>",
        // Android's and Kotlin's code calls these on the interface, not on the library's classes.
        "kotlin/jvm/internal/ClassReference.getMembers",
        "kotlin/jvm/internal/ClassReference.getConstructors",
        "kotlin/jvm/internal/ClassReference.getObjectInstance",
        "kotlin/jvm/internal/ClassReference.findJavaDeclaration",
        "kotlin/jvm/internal/ClassReference.Companion",
        "kotlin/jvm/internal/PackageReference.getMembers",
        // Inside the library.
        "kotlin/reflect/full/Java8RepeatableContainerLoader\$Cache.*",
        "kotlin/reflect/full/K1ImplementationKt.*",
        "kotlin/reflect/full/KClassifiers.createTypeImpl",
        "kotlin/reflect/full/KClassifiers.checkArgumentsSize",
        "kotlin/reflect/jvm/ReflectedLambdaFakeContainerSource.*",
        "kotlin/reflect/WildcardTypeImpl\$Companion.*",
        "kotlin/reflect/full/KClasses\$allSupertypes\$2.*",
    )

    /** What a reference class has besides its constructors (which are replaced by checked ones). */
    private val deniedOnReferences = setOf(
        "<init>", "call", "callBy", "compute", "computeReflected", "getReflected", "findJavaDeclaration",
        "get", "set", "invoke", "getDelegate", "getGetter", "getSetter",
    )

    /** Members that hand out a callable and are open: the accessor's own property, and a lambda nobody can call that way. */
    private val callablesThatMayLeave = setOf("getProperty", "reflect")

    /** Other libraries' members that hand out a callable, each always the same one of their own. */
    private val reviewedInLibraries = setOf("kotlinx/coroutines/channels/BufferedChannelKt.createSegmentFunction")

    @Test
    fun `everyMemberOfKotlinReflectionIsReviewed`() {
        val unreviewed = reflectionTypes().flatMap { type ->
            membersOf(type).filter { (name, descriptor) ->
                KotlinReflectionPolicy.ruleFor(MemberRef(type.name, name, descriptor)) == null && !isReviewedDenied(type.name, name)
            }.map { (name, descriptor) -> "${type.name}.$name$descriptor" }
        }

        assertEquals(emptyList(), unreviewed, "classify these in KotlinReflectionPolicy or add them to reviewedDenied")
    }

    @Test
    fun `what is denied on purpose stays denied`() {
        for (type in reflectionTypes()) {
            for ((name, descriptor) in membersOf(type).filter { isReviewedDenied(type.name, it.first) }) {
                assertEquals(null, KotlinReflectionPolicy.ruleFor(MemberRef(type.name, name, descriptor)), "${type.name}.$name")
            }
        }
        assertEquals(null, KotlinReflectionPolicy.ruleFor(MemberRef("kotlin/reflect/MadeUp", "getName", "()Ljava/lang/String;")))
        assertEquals(null, KotlinReflectionPolicy.ruleFor(MemberRef("kotlin/reflect/KClass", "getMembers", "()Ljava/util/List;")))
    }

    @Test
    fun `no open member hands out a callable, except the reviewed ones`() {
        val leaking = reflectionTypes().flatMap { type ->
            membersOf(type)
                .filter { (name, descriptor) -> KotlinReflectionPolicy.ruleFor(MemberRef(type.name, name, descriptor)) == MemberRule.Allow }
                .filter { (name, descriptor) -> name !in callablesThatMayLeave && isCallable(returned(descriptor)) }
                .map { (name, descriptor) -> "${type.name}.$name$descriptor" }
        }

        assertEquals(emptyList(), leaking)
    }

    @Test
    fun `every redirect stands for a member of the library and leads to a method of the stub`() {
        val stub = KotlinReflectionStub::class.java.methods.filter { Modifier.isStatic(it.modifiers) }.map { it.name to Type.getMethodDescriptor(it) }.toSet()

        for ((ref, rule) in KotlinReflectionPolicy.allRedirects()) {
            val owner = Class.forName(ref.owner.replace('/', '.'))
            assertTrue(
                owner.methods.any { it.name == ref.name && Type.getMethodDescriptor(it) == ref.descriptor } || ref.name == "invoke",
                "Kotlin has no ${ref.owner}.${ref.name}${ref.descriptor}",
            )
            assertEquals(owner.isInterface, rule.onInterface, "${ref.owner}.${ref.name}")
            assertTrue(rule.name to rule.descriptor in stub, "the stub lacks ${rule.name}${rule.descriptor}")
        }
    }

    @Test
    fun `every checked reference has the constructors of the original and a final lookup`() {
        assertEquals(17, KotlinReflectionPolicy.CHECKED_REFERENCES.size)
        for ((original, checked) in KotlinReflectionPolicy.CHECKED_REFERENCES) {
            val library = Class.forName(original.replace('/', '.'))
            val replacement = Class.forName(checked.replace('/', '.'))

            assertEquals(library, replacement.superclass)
            assertEquals(library.constructors.map(Type::getConstructorDescriptor).toSet(), replacement.constructors.map(Type::getConstructorDescriptor).toSet())
            assertEquals(Modifier.isAbstract(library.modifiers), Modifier.isAbstract(replacement.modifiers), original)
            val lookup = replacement.declaredMethods.single { it.name == "computeReflected" && !it.isBridge }
            assertTrue(Modifier.isFinal(lookup.modifiers), original)
        }
    }

    @Test
    fun `reflection on reflection is as open as a direct call`() {
        noteAnUntrustedPlugin()
        val closed = listOf(
            KDeclarationContainer::class.java to "getMembers",
            KClass::class.java to "getConstructors",
            KCallable::class.java to "call",
            Class.forName("kotlin.reflect.full.KClasses") to "getPrimaryConstructor",
            Class.forName("kotlin.jvm.internal.Reflection") to "property1",
            Class.forName("kotlin.jvm.internal.PropertyReference1Impl") to "<init>",
            (String::class as Any).javaClass to "getSimpleName",
            Class.forName("com.fasterxml.jackson.module.kotlin.ReflectionCache") to "kotlinFromJava",
        )
        for ((type, name) in closed) assertFalse(ReflectionStub.isReflectionAllowed(type, name), "$type.$name")
        for ((type, name) in listOf(KClass::class.java to "getSimpleName", KProperty::class.java to "getName")) {
            assertTrue(ReflectionStub.isReflectionAllowed(type, name), "$type.$name")
        }
    }

    @Test
    fun `classes that hold callables of any class are closed to untrusted plugins only`() {
        val closed = listOf(
            "kotlin.reflect.jvm.internal.KClassImpl",
            "kotlin.reflect.jvm.internal.UtilKt",
            "com.fasterxml.jackson.module.kotlin.ReflectionCache",
            "com.fasterxml.jackson.module.kotlin.MethodValueCreator\$Companion",
            "javax.crypto.SealedObject",
            "java.security.SignedObject",
        )
        for (name in closed) {
            assertFalse(PluginSecurityPolicy.isClassAllowed(name), name)
            assertTrue(PluginSecurityPolicy.isClassAllowed(name, isTrusted = true), name)
        }
        for (name in listOf("kotlin.reflect.jvm.internal.KotlinReflectionInternalError", "com.fasterxml.jackson.module.kotlin.ExtensionsKt")) {
            assertTrue(PluginSecurityPolicy.isClassAllowed(name), name)
        }
    }

    /** A library that plugins may use must not become a way round the table. */
    @Test
    fun `no other library that plugins may use hands out Kotlin callables`() {
        val handing = classPathJars().filterNot { it.name.startsWith("kotlin-") }.flatMap { jar ->
            classesOf(jar) { name -> isOpenToPlugins(name) }.flatMap { type ->
                membersOf(type).filter { (_, descriptor) -> isCallable(returned(descriptor)) }.map { "${type.name}.${it.first}" }
            }
        }

        assertEquals(emptySet(), handing.toSet() - reviewedInLibraries)
    }

    private fun isOpenToPlugins(internalName: String) =
        !internalName.startsWith("com/lagradost/runtime/") && !internalName.startsWith("com/example/") &&
            PluginSecurityPolicy.isClassAllowed(internalName.replace('/', '.'))

    private fun isReviewedDenied(owner: String, name: String) = "$owner.*" in reviewedDenied || "$owner.$name" in reviewedDenied ||
        (isReference(owner) && name in deniedOnReferences)

    private fun isReference(owner: String) = owner.startsWith("kotlin/jvm/internal/") && KCallable::class.java.isAssignableFrom(Class.forName(owner.replace('/', '.')))

    private fun returned(descriptor: String): Type = if (descriptor.startsWith("(")) Type.getReturnType(descriptor) else Type.getType(descriptor)

    private fun isCallable(type: Type): Boolean = type.sort == Type.OBJECT && (type.className.startsWith("kotlin.reflect.") || type.className.startsWith("kotlin.jvm.internal.")) &&
        KCallable::class.java.isAssignableFrom(Class.forName(type.className, false, javaClass.classLoader))

    /** The guarded types of the Kotlin that ships, except those a plugin cannot load at all. */
    private fun reflectionTypes(): List<ClassNode> = listOf(KCallable::class.java, KVisibility::class.memberProperties.first().javaClass)
        .map { File(it.protectionDomain.codeSource.location.toURI()) }.distinct()
        .flatMap { jar -> classesOf(jar) { KotlinReflectionPolicy.isGuardedOwner(it) && !KotlinReflectionPolicy.isClosedClass(it.replace('/', '.')) } }
        .also { assertTrue(it.size > 60, "only ${it.size}") }

    /** Name and descriptor of what other classes can use: public and protected, not made by the compiler. */
    private fun membersOf(type: ClassNode): List<Pair<String, String>> {
        val open = Opcodes.ACC_PUBLIC or Opcodes.ACC_PROTECTED
        fun isOpen(access: Int) = access and open != 0 && access and Opcodes.ACC_SYNTHETIC == 0
        if (type.access and Opcodes.ACC_PUBLIC == 0) return emptyList()
        return type.methods.filter { isOpen(it.access) }.map { it.name to it.desc } + type.fields.filter { isOpen(it.access) }.map { it.name to it.desc }
    }

    private fun classPathJars(): List<File> = System.getProperty("java.class.path").split(File.pathSeparator).map(::File).filter { it.extension == "jar" && it.exists() }

    private fun classesOf(jar: File, wanted: (String) -> Boolean): List<ClassNode> = ZipFile(jar).use { zip ->
        zip.entries().asSequence()
            .filter { it.name.endsWith(".class") && !it.name.startsWith("META-INF/") && wanted(it.name.removeSuffix(".class")) }
            .map { entry -> ClassNode().also { node -> zip.getInputStream(entry).use { ClassReader(it).accept(node, ClassReader.SKIP_CODE) } } }
            .toList()
    }

    /** Without one in the process nobody is refused anything new (see `PluginTrust`). */
    private fun noteAnUntrustedPlugin() = CompatPluginClassLoader(emptyArray(), SafePluginClassLoader(javaClass.classLoader)).close()
}
