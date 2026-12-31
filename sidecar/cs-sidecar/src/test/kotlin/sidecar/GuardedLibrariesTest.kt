package sidecar

import com.lagradost.runtime.library.LibraryGuards
import com.lagradost.runtime.security.CallRewrites
import com.lagradost.runtime.security.PluginSecurityPolicy
import org.objectweb.asm.ClassReader
import org.objectweb.asm.Handle
import org.objectweb.asm.Opcodes
import org.objectweb.asm.tree.ClassNode
import org.objectweb.asm.tree.InvokeDynamicInsnNode
import org.objectweb.asm.tree.MethodInsnNode
import java.io.File
import java.io.InputStream
import java.util.zip.ZipFile
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * Looks through every library the sidecar is shipped with, for classes that act for whoever asks: call
 * members by reflection or handles, find classes by name, define them, make proxies, open addresses,
 * files, sockets or programs, look hosts up. In a library plugins can use, each must have its guards or
 * be reviewed here. When a new version of a library brings another one, this fails.
 *
 * Private methods count: a plugin's reflection reaches them, unless they take or give something that has
 * a closed type, or take a method or field (`ReflectionStub.isReflectionAllowed`).
 */
class GuardedLibrariesTest {

    @Test
    fun `every library class that acts for a plugin is guarded or reviewed`() {
        val guarded = LibraryGuards.weavers().keys
        val found = libraryClasses.values.filter { it.isActing }.map { it.name.replace('/', '.') }
        val open = found.filter { PluginSecurityPolicy.isClassAllowed(it) }.toSortedSet()
        assertTrue(open.size >= 100, "found only $open")

        assertEquals(emptyList(), open.filter { name -> name !in guarded && REVIEWED.none { name.startsWith(it) } })
        assertEquals(emptyList(), REVIEWED.filter { reviewed -> open.none { it.startsWith(reviewed) } }, "no longer there")
        assertEquals(emptyList(), guarded.filter { it !in found }, "nothing to guard")
    }

    /** A closed class can still be handed out as something open, and is then called by that. */
    @Test
    fun `every closed class that acts and has an open parent is guarded or reviewed`() {
        val guarded = LibraryGuards.weavers().keys
        val found = libraryClasses.values.filter { type -> type.isActing && !isOpen(type.name) && parentsOf(type).any { it !in MARKERS && isOpen(it) } }
            .map { it.name.replace('/', '.') }.toSortedSet()

        assertEquals(HANDED_OUT.keys.toSortedSet(), found.filterNot { it in guarded }.toSortedSet())
        assertTrue(COMPILER in found, "$found")
    }

    /** What it inherits could be called by its open name. */
    @Test
    fun `no open class has a parent that opens files, defines classes or calls for a plugin`() {
        val found = libraryClasses.values.filter { type -> isOpen(type.name) && parentsOf(type).any { it in libraryClasses && ClosedParent.isOne(it) } }

        assertEquals(emptyList(), found.map { it.name })
    }

    private object ClosedParent {
        private val PREFIXES = listOf("okio/", "org/mozilla/", "kotlinx/io/files/", "kotlin/io/path/")

        fun isOne(name: String) = PREFIXES.any(name::startsWith) && !PluginSecurityPolicy.isClassAllowed(name.replace('/', '.'))
    }

    @Test
    fun `what has a stand-in needs no guard`() {
        val replaced = CallRewrites.all().keys.filter { it.owner == "kotlin/jvm/internal/Intrinsics" }.map { it.name + it.descriptor }.toSet()

        assertEquals(libraryClasses.getValue("kotlin/jvm/internal/Intrinsics").actingMethods, replaced)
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
        val found = libraryClasses.values.filter { isOpen(it.name) }.flatMap { it.openersByText }.toSortedSet()

        assertEquals(DESCRIBE_ONLY.toSortedSet(), found)
    }

    private fun isOpen(name: String) = PluginSecurityPolicy.isClassAllowed(name.replace('/', '.'))

    private fun parentsOf(type: LibraryClass): Set<String> {
        val parents = LinkedHashSet<String>()
        fun add(child: LibraryClass) {
            for (parent in child.parents) if (parents.add(parent)) libraryClasses[parent]?.let(::add)
        }
        add(type)
        return parents
    }

    /** What the tests ask of a class. All classes with their code would take more memory than Gradle gives the tests. */
    private class LibraryClass(type: ClassNode) {
        val name: String = type.name
        val parents: List<String> = type.interfaces + listOfNotNull(type.superName)
        val actingMethods = type.methods.filter { method -> method.instructions.any(::isAct) }.map { it.name + it.desc }.toSet()
        val isActing get() = actingMethods.isNotEmpty()
        val openersByText = type.methods.filter { !isHandedAFile(it.desc) && it.access and Opcodes.ACC_SYNTHETIC == 0 }
            .filter { method -> method.instructions.any { it is MethodInsnNode && isOpenedByText(it) } }
            .map { "${type.name.replace('/', '.')}.${it.name}" }
    }

    private companion object {
        val libraryClasses: Map<String, LibraryClass> by lazy {
            ShippedProgram.classPath.flatMap(::classesOf).filter { type -> OWN.none { type.name.replace('/', '.').startsWith(it) } }.associateBy { it.name }
        }

        /** Of a library, or of the sidecar itself, which lies in a folder while the tests run. */
        fun classesOf(place: File): List<LibraryClass> =
            if (place.isDirectory) place.walk().filter { it.extension == "class" }.map { libraryClass(it.inputStream()) }.toList()
            else ZipFile(place).use { zip ->
                zip.entries().asSequence().filter { it.name.endsWith(".class") && !it.name.startsWith("META-INF") }
                    .map { libraryClass(zip.getInputStream(it)) }.toList()
            }

        fun libraryClass(content: InputStream) =
            LibraryClass(ClassNode().also { type -> content.use { ClassReader(it).accept(type, ClassReader.SKIP_DEBUG) } })

        fun isHandedAFile(descriptor: String) = descriptor.substringBefore(')').let { "java/io/File;" in it || "java/nio/file/Path;" in it }

        fun isOpenedByText(call: MethodInsnNode): Boolean {
            val isByText = call.desc.startsWith("(Ljava/lang/String;") || call.desc.startsWith("(Ljava/net/URI;")
            return isByText && (call.name == "<init>" && call.owner in FILE_TYPES || call.owner == "java/nio/file/Paths" || call.owner == "java/nio/file/Path")
        }

        fun isAct(instruction: Any): Boolean = when (instruction) {
            is MethodInsnNode -> isAct(instruction.owner, instruction.name, instruction.desc)
            is InvokeDynamicInsnNode -> instruction.bsmArgs.any { it is Handle && isAct(it.owner, it.name, it.desc) }
            else -> false
        }

        fun isAct(owner: String, name: String, descriptor: String): Boolean = when (owner) {
            "java/lang/reflect/Field" -> (name.startsWith("get") || name.startsWith("set")) && descriptor.startsWith("(Ljava/lang/Object;")
            "java/net/InetSocketAddress" -> name == "<init>" && descriptor == "(Ljava/lang/String;I)V"
            "java/net/Socket", "java/net/DatagramSocket", "java/net/ServerSocket" -> name in SOCKET_USES || name == "<init>" && descriptor != "()V"
            "javax/net/SocketFactory", "javax/net/ssl/SSLSocketFactory" -> name == "createSocket" && descriptor != "()Ljava/net/Socket;"
            "java/awt/Desktop" -> true
            "java/nio/file/Files" -> name in FILE_USES
            else -> name in ACTS[owner].orEmpty() || isAnywhere(name, descriptor)
        }

        /** By name alone: class loaders and `Unsafe` have many subclasses and copies. */
        fun isAnywhere(name: String, descriptor: String) = name == "allocateInstance" ||
            name == "loadClass" && descriptor.startsWith("(Ljava/lang/String;") ||
            name.startsWith("define") && ("[B" in descriptor || "java/nio/ByteBuffer" in descriptor)

        /** The app's own code answers for itself. */
        val OWN = listOf("sidecar.", "com.lagradost.runtime.", "android.", "androidx.preference.")

        /** Parents by which nothing can be called that acts. */
        val MARKERS = setOf(
            "java/lang/Object", "java/lang/Cloneable", "java/lang/Comparable", "java/lang/AutoCloseable", "java/lang/Enum", "java/lang/Record",
            "java/lang/Throwable", "java/lang/Exception", "java/lang/RuntimeException", "java/lang/Error", "java/io/Serializable", "java/io/Closeable",
        )
        const val COMPILER = "org.mozilla.javascript.optimizer.Codegen"

        /** Members that act, by their class. */
        val ACTS = mapOf(
            "java/lang/reflect/Method" to setOf("invoke"),
            "java/lang/reflect/Constructor" to setOf("newInstance"),
            "java/lang/reflect/Proxy" to setOf("newProxyInstance"),
            "java/lang/Class" to setOf("newInstance", "forName"),
            "java/lang/invoke/MethodHandle" to setOf("invoke", "invokeExact", "invokeWithArguments"),
            "java/lang/invoke/MethodHandles\$Lookup" to setOf(
                "findVirtual", "findStatic", "findConstructor", "findSpecial", "findClass", "findGetter", "findSetter", "findStaticGetter", "findStaticSetter",
                "findVarHandle", "findStaticVarHandle", "unreflect", "unreflectConstructor", "unreflectSpecial", "unreflectGetter", "unreflectSetter", "bind",
            ),
            "java/util/ServiceLoader" to setOf("load", "loadInstalled"),
            "java/io/ObjectInputStream" to setOf("<init>", "readObject", "readUnshared", "defaultReadObject", "readFields"),
            "java/lang/Runtime" to setOf("exec", "load", "loadLibrary", "exit", "halt"),
            "java/lang/System" to setOf("load", "loadLibrary", "exit"),
            "java/lang/ProcessBuilder" to setOf("<init>", "start"),
            "java/net/URL" to setOf("openStream", "openConnection", "getContent"),
            "java/net/URLClassLoader" to setOf("<init>", "newInstance"),
            "java/net/InetAddress" to setOf("getByName", "getAllByName"),
            "java/nio/channels/FileChannel" to setOf("open"),
            "java/nio/channels/AsynchronousFileChannel" to setOf("open"),
            "java/nio/channels/SocketChannel" to setOf("open", "connect", "bind"),
            "java/nio/channels/AsynchronousSocketChannel" to setOf("open", "connect", "bind"),
            "java/nio/channels/ServerSocketChannel" to setOf("open", "bind"),
            "java/nio/channels/DatagramChannel" to setOf("open", "connect", "bind", "send"),
        )
        val SOCKET_USES = setOf("connect", "bind", "send", "accept")

        /** Of `Files`: all but those that only tell about a place. */
        val FILE_USES = java.nio.file.Files::class.java.methods.map { it.name }.toSet() -
            setOf("exists", "notExists", "isDirectory", "isRegularFile", "isSymbolicLink", "isReadable", "isWritable", "isExecutable", "isHidden", "size")

        private const val USED_AT_ONCE = "an action that the closed method making it runs and lets go"
        private const val NEEDS_A_STREAM = "acts only in `readObject`, with an `ObjectInputStream`, which plugins do not get"

        /** Closed classes with an open parent, and what that parent lets a plugin have them do. */
        val HANDED_OUT = mapOf(
            "com.google.protobuf.UnsafeUtil\$1" to USED_AT_ONCE,
            "kotlin.reflect.jvm.internal.KDeclarationContainerImpl" to "finds a marker class of Kotlin by its fixed name",
            "org.conscrypt.DuckTypedPSKKeyManager" to "calls three members of the key manager it was made for; not used here",
            "org.antlr.runtime.debug.RemoteDebugEventSocketListener" to "only a parser built for debugging makes one, and none here is",
            "org.conscrypt.NativeLibraryLoader\$1" to USED_AT_ONCE,
            "org.conscrypt.NativeLibraryLoader\$2" to USED_AT_ONCE,
            "org.conscrypt.OpenSSLECPrivateKey" to NEEDS_A_STREAM,
            "org.conscrypt.OpenSSLECPublicKey" to NEEDS_A_STREAM,
            "org.conscrypt.OpenSSLRSAPrivateCrtKey" to NEEDS_A_STREAM,
            "org.conscrypt.OpenSSLRSAPrivateKey" to NEEDS_A_STREAM,
            "org.conscrypt.OpenSSLRSAPublicKey" to NEEDS_A_STREAM,
            "org.mozilla.javascript.PolicySecurityController\$3" to USED_AT_ONCE,
            "org.mozilla.javascript.SecureCaller\$2" to USED_AT_ONCE,
            "org.conscrypt.OpenSSLAeadCipher" to "makes an exception of the JDK by its fixed name",
            "org.conscrypt.TrustManagerImpl" to "reads two values of a TLS session by their fixed names",
        )

        /** They call, find or open only what they were written for, whatever a plugin hands them. */
        val FIXED_TARGETS = listOf(
            "androidx.compose.ui.text.platform.AwtFontUtils", "androidx.compose.ui.text.platform.InternalFontApiChecker",
            "androidx.compose.ui.text.platform.JetBrainsRuntimeFontFamilies", "com.fasterxml.jackson.core.util.VersionUtil",
            "com.fasterxml.jackson.databind.ext.Java7Support", "com.fasterxml.jackson.databind.jdk14.JDK14Util",
            "com.fasterxml.jackson.module.kotlin.InternalCommonsKt\$defaultConstructorMarker", "com.google.gson.internal.sql.SqlTypesSupport", "com.google.gson.internal.ReflectionAccessFilterHelper",
            "com.google.gson.internal.UnsafeAllocator", "com.google.gson.internal.reflect.ReflectionHelper", "com.lagradost.nicehttp.OkioHelper",
            "kotlin.coroutines.jvm.internal.", "kotlin.internal.", "kotlin.jvm.internal.Reflection", "kotlin.reflect.full.Java8RepeatableContainerLoader",
            "kotlinx.coroutines.debug.internal.DebugProbesImpl", "kotlinx.coroutines.internal.ConcurrentKt",
            "kotlinx.coroutines.internal.StackTraceRecoveryKt", "kotlinx.serialization.internal.CachingKt",
            "okhttp3.internal.platform.BouncyCastlePlatform", "okhttp3.internal.platform.ConscryptPlatform",
            "okhttp3.internal.platform.Jdk8WithJettyBootPlatform\$", "okhttp3.internal.platform.OpenJSSEPlatform",
            "org.jsoup.helper.AuthenticationHandler", "org.jsoup.helper.Regex", "org.jsoup.helper.RequestDispatch",
            "org.mozilla.javascript.ImplementationVersion", "org.mozilla.javascript.JavaMembers_jdk11", "org.mozilla.javascript.ScriptRuntime",
        )

        /** They load the services of one interface of the library's own, or of file systems, from the program's class path. */
        val OWN_SERVICES = listOf(
            "com.fasterxml.jackson.databind.ObjectMapper", "com.fasterxml.jackson.databind.cfg.MapperBuilder", "com.fasterxml.jackson.databind.ext.NioPathDeserializer",
            "dev.whyoleg.cryptography.", "kotlinx.coroutines.internal.CoroutineExceptionHandlerImplKt", "kotlinx.coroutines.internal.MainDispatcherLoader",
        )

        /** `readObject` and its like, which need an `ObjectInputStream`; plugins get none, and no open class makes one. */
        val READ_AS_OBJECTS = listOf(
            "okio.ByteString", "org.mozilla.javascript.IdScriptableObject",
            "org.mozilla.javascript.NativeCollectionIterator", "org.mozilla.javascript.NativeJavaPackage", "org.mozilla.javascript.NativeWeakMap",
            "org.mozilla.javascript.NativeWeakSet", "org.mozilla.javascript.Slot",
        )

        /** They are handed a `Path`, which is checked at the plugin's call; the subtitles go to a new file in one folder of their own. */
        val HANDED_A_PATH = listOf(
            "com.lagradost.cloudstream3.subtitles.SubtitleResource", "io.ktor.util.cio.FileChannelsAtNioPathKt", "okio.Okio__JvmOkioKt",
            "org.jsoup.helper.DataUtil",
        )

        /**
         * The function's body is copied into whoever calls it, and rewritten there (`exitProcess`), or fails when
         * called (`loadServices`). `application` ends the plugin's own process, after windows it cannot open.
         */
        val COPIED_OR_OWN = listOf("androidx.compose.ui.window.Application_desktopKt", "io.ktor.util.reflect.ServiceLoaderKt", "kotlin.system.ProcessKt")

        /** The class it finds by name goes on to `ClassUtil`, which asks. */
        val ASKS_LATER = listOf("com.fasterxml.jackson.databind.ext.OptionalHandlerFactory")

        /** Stand-ins take its calls: `CallRewrites`. */
        val REPLACED = listOf("kotlin.jvm.internal.Intrinsics")

        /** Members of annotations, constants of enums, wrappers of value classes, copies of exceptions. */
        val HARMLESS_TARGETS = listOf(
            "com.fasterxml.jackson.databind.util.ClassUtil\$EnumTypeLocator", "com.google.gson.internal.bind.TypeAdapters\$EnumTypeAdapter",
            "kotlin.reflect.full.KAnnotatedElements",
        )

        /**
         * They read the fields of the very element they are handed, or make a proxy whose calls end in the
         * plugin's own script, with a handler of Rhino's as its only argument.
         */
        val MADE_FOR_IT = listOf(
            "androidx.compose.ui.Actual_jvmAndAndroidKt", "org.mozilla.javascript.engine.RhinoScriptEngine", "org.mozilla.javascript.jdk18.VMBridge_jdk18",
        )

        /**
         * Connections to the web and what they look up, which have guards of their own (`URLStub`, the app's proxy
         * selector, `ConnectPlan`). `Platform` connects a socket it is handed, and no plugin gets hold of one.
         */
        val NETWORK = listOf(
            "com.lagradost.nicehttp.DnsKt", "okhttp3.Dns\$Companion\$DnsSystem", "okhttp3.internal.connection.RouteSelector",
            "okhttp3.internal.platform.Platform", "org.jsoup.helper.UrlConnectionExecutor",
        )

        val FILE_TYPES = setOf(
            "java/io/File", "java/io/FileInputStream", "java/io/FileOutputStream", "java/io/RandomAccessFile", "java/io/FileReader", "java/io/FileWriter",
            "java/io/PrintStream", "java/io/PrintWriter", "java/util/Formatter", "java/util/zip/ZipFile", "java/util/jar/JarFile",
        )

        /** They give a `File` or a path that is checked when the plugin uses it, ask first themselves, or look below the folder of Java. */
        val DESCRIBE_ONLY = listOf(
            "androidx.compose.ui.text.platform.JetBrainsRuntimeFontFamilies.cacheJetBrainsRuntimeEmbeddedFonts",
            "androidx.compose.ui.text.platform.JetBrainsRuntimeFontFamilies.getJavaHomePath",
            "androidx.compose.ui.text.platform.JetBrainsRuntimeFontFamilies.getJbrEmbeddedFontsPath",
            "com.fasterxml.jackson.core.TokenStreamFactory._optimizedStreamFromURL",
            "com.fasterxml.jackson.databind.deser.std.FromStringDeserializer\$Std._deserialize",
            "com.fasterxml.jackson.databind.ext.NioPathDeserializer.deserialize",
            "com.lagradost.cloudstream3.plugins.PluginData.toSitePlugin", "com.lagradost.cloudstream3.plugins.PluginManager.getPluginPath",
            "com.lagradost.cloudstream3.subtitles.SubtitleResource.tempRoot", "kotlin.io.FilePathComponents.subPath", "okio.Path.toFile", "okio.Path.toNioPath",
        )

        val REVIEWED = FIXED_TARGETS + OWN_SERVICES + READ_AS_OBJECTS + HANDED_A_PATH + COPIED_OR_OWN + ASKS_LATER + REPLACED +
            HARMLESS_TARGETS + MADE_FOR_IT + NETWORK
    }
}
