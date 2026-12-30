package sidecar

import com.lagradost.runtime.library.LibraryGuards
import com.lagradost.runtime.security.PluginSecurityPolicy
import org.objectweb.asm.ClassReader
import org.objectweb.asm.Handle
import org.objectweb.asm.Opcodes
import org.objectweb.asm.tree.ClassNode
import org.objectweb.asm.tree.InvokeDynamicInsnNode
import org.objectweb.asm.tree.MethodInsnNode
import java.io.File
import java.util.zip.ZipFile
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/**
 * Looks through every library the sidecar is shipped with, for classes that call members by reflection,
 * open addresses or look hosts up. In a library plugins can use, each must have its guards or be
 * reviewed here. When a new version of a library brings another one, this fails.
 */
class GuardedLibrariesTest {

    @Test
    fun `every library class that acts for a plugin is guarded or reviewed`() {
        val guarded = LibraryGuards.weavers().keys
        val found = classPathJars().flatMap(::actingClasses).filter { name -> OWN.none { name.startsWith(it) } }.toSortedSet()
        assertTrue(found.size >= guarded.size, "found only $found")

        assertEquals(emptyList(), found.filter { name -> name !in guarded && REVIEWED.none { name.startsWith(it) } })
        assertEquals(emptyList(), REVIEWED.filter { reviewed -> found.none { it.startsWith(reviewed) } }, "no longer there")
    }

    @Test
    fun `what is reviewed as closed is closed`() {
        for (name in CLOSED) assertFalse(PluginSecurityPolicy.isClassAllowed(name), name)
    }

    @Test
    fun `every guarded class is on the class path and fits its guards`() {
        for ((name, weaver) in LibraryGuards.weavers()) {
            val original = checkNotNull(javaClass.classLoader.getResourceAsStream(name.replace('.', '/') + ".class")) { name }.use { it.readBytes() }
            assertTrue(weaver.apply(original).size > original.size, name)
        }
    }

    /**
     * A file or path a plugin hands on is checked at its call (`FileRules`), and so is the text it makes
     * one of. A library that opens a file by a text itself would get round that.
     */
    @Test
    fun `no open library member opens a file by a text`() {
        val found = classPathJars().flatMap(::openersByText).filter { name -> OWN.none { name.startsWith(it) } }.toSortedSet()

        assertEquals(DESCRIBE_ONLY.toSortedSet(), found)
    }

    private fun openersByText(jar: File): List<String> = ZipFile(jar).use { zip ->
        zip.entries().asSequence().filter { it.name.endsWith(".class") && !it.name.startsWith("META-INF") }
            .filter { PluginSecurityPolicy.isClassAllowed(it.name.removeSuffix(".class").replace('/', '.')) }
            .map { entry -> ClassNode().also { type -> zip.getInputStream(entry).use { ClassReader(it).accept(type, ClassReader.SKIP_DEBUG) } } }
            .flatMap { type ->
                val name = type.name.replace('/', '.')
                type.methods.filter { isVisible(it.access) && !isHandedAFile(it.desc) }
                    .filter { method -> method.instructions.any { it is MethodInsnNode && isOpenedByText(it) } }.map { "$name.${it.name}" }
            }.toList()
    }

    private fun isHandedAFile(descriptor: String) =
        descriptor.substringBefore(')').let { "java/io/File;" in it || "java/nio/file/Path;" in it }

    private fun isVisible(access: Int) = access and (Opcodes.ACC_PUBLIC or Opcodes.ACC_PROTECTED) != 0 && access and Opcodes.ACC_SYNTHETIC == 0

    private fun isOpenedByText(call: MethodInsnNode): Boolean {
        val isByText = call.desc.startsWith("(Ljava/lang/String;") || call.desc.startsWith("(Ljava/net/URI;")
        return isByText && (call.name == "<init>" && call.owner in FILE_TYPES || call.owner == "java/nio/file/Paths" || call.owner == "java/nio/file/Path")
    }

    private fun classPathJars() = System.getProperty("java.class.path").split(File.pathSeparator).filter { it.endsWith(".jar") }.map(::File)

    /** Empty for a library no class of which is open to plugins. */
    private fun actingClasses(jar: File): List<String> = ZipFile(jar).use { zip ->
        val classes = zip.entries().asSequence().filter { it.name.endsWith(".class") && !it.name.startsWith("META-INF") }.toList()
        val isOpen = classes.any { PluginSecurityPolicy.isClassAllowed(it.name.removeSuffix(".class").replace('/', '.')) }
        if (!isOpen) return emptyList()
        classes.mapNotNull { entry ->
            val type = ClassNode()
            zip.getInputStream(entry).use { ClassReader(it).accept(type, ClassReader.SKIP_DEBUG) }
            type.name.replace('/', '.').takeIf { type.methods.any { method -> method.instructions.any(::isAct) } }
        }
    }

    private fun isAct(instruction: Any): Boolean = when (instruction) {
        is MethodInsnNode -> isAct(instruction.owner, instruction.name, instruction.desc)
        is InvokeDynamicInsnNode -> instruction.bsmArgs.any { it is Handle && isAct(it.owner, it.name, it.desc) }
        else -> false
    }

    private fun isAct(owner: String, name: String, descriptor: String): Boolean = when (owner) {
        "java/lang/reflect/Method" -> name == "invoke"
        "java/lang/reflect/Constructor", "java/lang/Class" -> name == "newInstance"
        "java/lang/reflect/Field" -> (name.startsWith("get") || name.startsWith("set")) && descriptor.startsWith("(Ljava/lang/Object;")
        "java/net/URL" -> name == "openStream" || name == "openConnection" || name == "getContent"
        "java/net/InetAddress" -> name == "getByName" || name == "getAllByName"
        "java/net/InetSocketAddress" -> name == "<init>" && descriptor == "(Ljava/lang/String;I)V"
        else -> name == "allocateInstance"
    }

    private companion object {
        /** The app's own code answers for itself. */
        val OWN = listOf("sidecar.", "com.lagradost.runtime.", "android.", "androidx.preference.")

        /** They call or open only what they were written for, whatever a plugin hands them. */
        val FIXED_TARGETS = listOf(
            "androidx.compose.ui.text.platform.AwtFontUtils", "androidx.compose.ui.text.platform.InternalFontApiChecker",
            "androidx.compose.ui.text.platform.JetBrainsRuntimeFontFamilies", "com.fasterxml.jackson.core.util.VersionUtil",
            "com.fasterxml.jackson.databind.jdk14.JDK14Util", "com.google.gson.internal.ReflectionAccessFilterHelper",
            "com.google.gson.internal.UnsafeAllocator", "com.google.gson.internal.reflect.ReflectionHelper", "com.lagradost.nicehttp.OkioHelper",
            "kotlin.coroutines.jvm.internal.", "kotlin.internal.", "kotlin.jvm.internal.Reflection", "kotlin.reflect.full.Java8RepeatableContainerLoader",
            "kotlin.reflect.jvm.internal.impl.", "kotlinx.coroutines.debug.internal.DebugProbesImpl", "kotlinx.coroutines.internal.ConcurrentKt",
            "kotlinx.coroutines.internal.FastServiceLoader", "okhttp3.internal.platform.Jdk8WithJettyBootPlatform", "okio.ByteString",
            "org.jsoup.helper.AuthenticationHandler", "org.jsoup.helper.Regex", "org.jsoup.helper.RequestDispatch",
            "org.mozilla.javascript.ImplementationVersion", "org.mozilla.javascript.JavaMembers_jdk11", "org.mozilla.javascript.Kit",
            "org.mozilla.javascript.ScriptRuntime",
        )

        /** Members of annotations, constants of enums, wrappers of value classes, copies of exceptions. */
        val HARMLESS_TARGETS = listOf(
            "com.fasterxml.jackson.databind.util.ClassUtil\$EnumTypeLocator", "com.google.gson.internal.bind.TypeAdapters\$EnumTypeAdapter",
            "kotlin.reflect.full.KAnnotatedElements", "kotlin.reflect.jvm.internal.ReflectKCallableKt", "kotlin.reflect.jvm.internal.UtilKt",
            "kotlin.reflect.jvm.internal.calls.AnnotationConstructorCallerKt", "kotlinx.coroutines.internal.ExceptionsConstructorKt",
        )

        /** They call only members made for them: annotated, composable, or a type's own `serializer()`; or its script function. */
        val MADE_FOR_IT = listOf(
            "androidx.compose.runtime.reflect.ComposableMethod", "androidx.compose.ui.Actual_jvmAndAndroidKt",
            "androidx.lifecycle.ClassesInfoCache\$MethodReference", "androidx.lifecycle.Lifecycling", "kotlinx.serialization.internal.PlatformKt",
            "org.mozilla.javascript.jdk18.VMBridge_jdk18",
        )

        /** Closed to plugins by name; `Codegen` makes classes only of the scripts themselves. */
        val CLOSED = listOf(
            "okio.internal.ResourceFileSystem", "org.mozilla.javascript.PolicySecurityController", "org.mozilla.javascript.SecureCaller",
            "org.mozilla.javascript.commonjs.", "org.mozilla.javascript.optimizer.",
        )

        /** Connections to the web and what they look up, which have guards of their own (`URLStub`, the app's proxy selector). */
        val NETWORK = listOf(
            "com.lagradost.nicehttp.DnsKt", "okhttp3.Dns\$Companion\$DnsSystem", "okhttp3.internal.connection.RouteSelector", "org.jsoup.helper.UrlConnectionExecutor",
        )

        val FILE_TYPES = setOf(
            "java/io/File", "java/io/FileInputStream", "java/io/FileOutputStream", "java/io/RandomAccessFile", "java/io/FileReader", "java/io/FileWriter",
            "java/io/PrintStream", "java/io/PrintWriter", "java/util/Formatter", "java/util/zip/ZipFile", "java/util/jar/JarFile",
        )

        /** They give a `File` or a path that is checked when the plugin uses it, or ask first themselves. */
        val DESCRIBE_ONLY = listOf(
            "com.fasterxml.jackson.core.TokenStreamFactory._optimizedStreamFromURL",
            "com.fasterxml.jackson.databind.deser.std.FromStringDeserializer\$Std._deserialize",
            "com.fasterxml.jackson.databind.ext.NioPathDeserializer.deserialize",
            "com.lagradost.cloudstream3.plugins.PluginData.toSitePlugin", "com.lagradost.cloudstream3.plugins.PluginManager.getPluginPath",
            "kotlin.io.FilePathComponents.subPath", "okio.Path.toFile", "okio.Path.toNioPath",
        )

        val REVIEWED = FIXED_TARGETS + HARMLESS_TARGETS + MADE_FOR_IT + CLOSED + NETWORK
    }
}
