package com.lagradost.runtime.testsupport

import com.lagradost.common.logging.LogBuffer
import com.lagradost.runtime.loader.CompatPluginClassLoader
import com.lagradost.runtime.loader.ExtensionLoader
import com.lagradost.runtime.loader.PluginBytecodeTransformer
import com.lagradost.runtime.loader.SafePluginClassLoader
import com.lagradost.runtime.loader.stubs.PluginFileSecurityStub
import com.lagradost.runtime.security.PluginSecurityBlockedException
import com.lagradost.runtime.security.PluginSecurityVerifier
import java.io.File
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.lang.reflect.Modifier
import java.security.KeyStore
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/**
 * Made-up plugins (packages below `com.example.`, compiled with the tests) that go through the real
 * way in: transformer, verifier, class loaders. [close] closes the loaders.
 */
class CompiledPlugins(private val folder: File, private val address: String = "") : AutoCloseable {

    private val loaders = mutableListOf<CompatPluginClassLoader>()
    private val folderBefore = PluginFileSecurityStub.customBaseDir

    init {
        // Never the folder of the person who runs the tests.
        PluginFileSecurityStub.customBaseDir = File(folder, "app")
    }

    override fun close() {
        loaders.forEach { ExtensionLoader.classLoaders.remove(it) }
        loaders.forEach { it.close() }
        PluginFileSecurityStub.customBaseDir = folderBefore
    }

    /** A JAR with the compiled test classes of [packageName], each through [change] first. */
    fun jarOf(packageName: String, change: (String, ByteArray) -> ByteArray = { _, bytes -> bytes }): File {
        val path = packageName.replace('.', '/')
        // Where the tests were compiled to, also when they run packed (GuardedWorld).
        val root = System.getProperty("java.class.path").split(File.pathSeparator).map(::File).first { File(it, path).isDirectory }
        val jar = File.createTempFile("plugin", ".jar", folder)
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

    fun transformed(jar: File): File = jar.also { PluginBytecodeTransformer.transform(it) }

    fun verified(jar: File): File = jar.also {
        try {
            PluginSecurityVerifier.verifyJar(it, "probe-plugin", isTrusted = false)
        } catch (blocked: PluginSecurityBlockedException) {
            throw AssertionError("the verifier refused it: ${blocked.violations}", blocked)
        }
    }

    fun load(jar: File, name: String, isTrusted: Boolean = false): Class<*> {
        val parent = SafePluginClassLoader(WithoutPlugins(javaClass.classLoader), isTrusted)
        val loader = CompatPluginClassLoader(arrayOf(jar.toURI().toURL()), parent)
        loaders += loader
        ExtensionLoader.classLoaders[loader] = PLUGIN
        return loader.loadClass(name).also(::handIn)
    }

    /** Gives a made-up plugin what it asks for by the name of a field: things it could not get by itself. */
    private fun handIn(plugin: Class<*>) {
        for (field in plugin.declaredFields.filter { Modifier.isPublic(it.modifiers) }) when (field.name) {
            "closedType" -> field.set(null, ClosedBean::class.java)
            "closedFile" -> field.set(null, Class.forName(ClosedBean::class.java.name + "Kt"))
            "closedObject" -> field.set(null, ClosedBean("made up"))
            "closedAddress" -> field.set(null, address)
            "outsideFolder" -> field.set(null, outsideFolder().toURI().toString())
            "outsideFile" -> field.set(null, File(folder, "outside.json").apply { writeText("{\"n\":1}") }.toURI().toString())
        }
    }

    private fun outsideFolder() = File(folder, "outside").apply {
        deleteRecursively()
        File(this, "folder").mkdirs()
        PluginFileSecurityStub.getStorageRootForPlugin(PLUGIN).run { resolveSibling(name + "2") }.mkdirs()
        for (name in listOf("read.json", "delete.txt", "rename.txt", "folder/a.txt")) File(this, name).writeText("{\"n\":1}")
        ZipOutputStream(File(this, "some.zip").outputStream()).use { it.putNextEntry(ZipEntry("made-up.txt")) }
        File(this, "some.p12").outputStream().use { KeyStore.getInstance("PKCS12").apply { load(null, null) }.store(it, CharArray(0)) }
    }

    /** Transformed, verified and loaded: what an untrusted plugin goes through. */
    fun install(packageName: String, name: String): Class<*> = load(verified(transformed(jarOf(packageName))), "$packageName.$name")

    private companion object {
        /** The name the guards know every made-up plugin by, and that of its folder. */
        const val PLUGIN = "UnknownPlugin"
    }

    /** The program's classes without the made-up plugins, which are compiled next to the tests. */
    private class WithoutPlugins(parent: ClassLoader) : ClassLoader(parent) {
        override fun loadClass(name: String, resolve: Boolean): Class<*> {
            if (name.startsWith("com.example.")) throw ClassNotFoundException(name)
            return super.loadClass(name, resolve)
        }
    }
}

/** The public functions without arguments of a made-up plugin's file. */
fun Class<*>.functions(): List<Method> =
    declaredMethods.filter { Modifier.isPublic(it.modifiers) && Modifier.isStatic(it.modifiers) && it.parameterCount == 0 && !it.isSynthetic }.sortedBy { it.name }

fun Class<*>.ask(function: String): Any? = try {
    getMethod(function).invoke(null)
} catch (failure: InvocationTargetException) {
    throw failure.targetException
}

/** Each function that did not answer `true`, with what it did instead. */
fun Class<*>.failures(): List<String> = functions().mapNotNull { use ->
    val blockedBefore = blocked().toSet()
    val answer = runCatching { use.invoke(null) }
    val newlyBlocked = blocked() - blockedBefore
    when {
        answer.getOrNull() != true -> "${use.name}: ${answer.exceptionOrNull()?.cause ?: answer.getOrNull()}"
        // A library may take a refusal for "not there" and do without: it works, only worse.
        newlyBlocked.isNotEmpty() -> "${use.name}: ${newlyBlocked.map { it.message }}"
        else -> null
    }
}

private fun blocked() = LogBuffer.getSnapshot().filter { entry -> "Plugin Security: Blocked" in entry.message && PROXIES.none { it in entry.message } }

/** What a script function called through an interface sees as `this`: it works, but shows none of its members. */
private val PROXIES = listOf("java.lang.reflect.Proxy", "jdk.proxy")

/** Refused by a guard, or because the member or class is not to be found; a script says so in its own words. */
fun isRefusal(error: Throwable?): Boolean = generateSequence(error) { it.cause }.take(MAX_CAUSES).any {
    it is SecurityException || it is ClassNotFoundException || it is NoSuchElementException ||
        it.javaClass.name in SAID_BY_LIBRARIES || it.javaClass.name.startsWith("org.mozilla.javascript.") ||
        it.message.orEmpty().let { said -> "Cannot locate class" in said || "is closed to plugins" in said }
}

/** How a library puts it that a class is not to be found. */
private val SAID_BY_LIBRARIES = setOf("com.fasterxml.jackson.databind.exc.InvalidTypeIdException")

/** Each function that was not refused, with what it gave or how else it failed. */
fun Class<*>.waysLeftOpen(ways: List<Method> = functions()): List<String> = ways.mapNotNull { way ->
    val answer = runCatching { way.invoke(null) }
    if (isRefusal(answer.exceptionOrNull())) null else "${way.name}: ${answer.exceptionOrNull()?.cause ?: answer.getOrNull()}"
}

private const val MAX_CAUSES = 20
