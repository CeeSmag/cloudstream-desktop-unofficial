package com.lagradost.runtime.testsupport

import com.lagradost.common.logging.LogBuffer
import com.lagradost.runtime.library.LibraryPacker
import com.lagradost.runtime.loader.ExtensionLoader
import com.lagradost.runtime.loader.stubs.PluginFileSecurityStub
import java.io.File
import java.lang.reflect.InvocationTargetException
import java.net.URLClassLoader
import kotlin.io.path.createTempDirectory

/**
 * The program's classes once more, in a class loader of their own, with the libraries packed the way
 * the build packs them: with their guards. (The test's own copies of the libraries have none.) Only
 * types of the JDK can be handed in and out.
 */
class GuardedWorld : AutoCloseable {

    private val home = createTempDirectory("guarded-world").toFile()

    val loader = run {
        LibraryPacker.pack(System.getProperty("java.class.path").split(File.pathSeparator).map(::File).filter(File::exists), home)
        val libraries = listOf("main.jar", "ui.jar").map { File(home, "lib/$it").toURI().toURL() }
        URLClassLoader(libraries.toTypedArray(), ClassLoader.getPlatformClassLoader())
    }

    /** Calls a function of an `object` by name. */
    fun call(owner: String, function: String, vararg arguments: Any?): Any? {
        val type = loader.loadClass(owner)
        val method = type.methods.single { it.name == function && it.parameterCount == arguments.size }
        return try {
            method.invoke(type.getField("INSTANCE").get(null), *arguments)
        } catch (failure: InvocationTargetException) {
            throw failure.targetException
        }
    }

    /** What a function of [PluginRuns] says, one line per function of the made-up plugin. */
    @Suppress("UNCHECKED_CAST")
    fun plugins(function: String, vararg arguments: Any?): List<String> = call(PluginRuns::class.java.name, function, *arguments) as List<String>

    override fun close() {
        loader.close()
        home.deleteRecursively()
    }

    companion object {
        /** One for all tests; it lasts as long as the test process. */
        val shared: GuardedWorld by lazy { GuardedWorld().also { Runtime.getRuntime().addShutdownHook(Thread(it::close)) } }
    }
}

/** What tests have made-up plugins do inside a [GuardedWorld]. */
object PluginRuns {

    /** Functions of an untrusted plugin that got through; empty when each was refused. */
    fun waysLeftOpen(folder: File, packageName: String, file: String): List<String> =
        CompiledPlugins(folder).use { it.install(packageName, file).waysLeftOpen() }

    /** The same for a JAR nobody transformed. */
    fun waysLeftOpenUntransformed(folder: File, packageName: String, file: String): List<String> =
        CompiledPlugins(folder).use { it.load(it.jarOf(packageName), "$packageName.$file").waysLeftOpen() }

    /** Functions that failed or did not answer `true`. */
    fun failures(folder: File, packageName: String, file: String): List<String> =
        CompiledPlugins(folder).use { it.install(packageName, file).failures() }

    /** What the guards wrote to the log while the function [use] ran. */
    fun blockedDuring(folder: File, packageName: String, file: String, use: String): List<String> = CompiledPlugins(folder).use { plugins ->
        val before = LogBuffer.getSnapshot().toSet()
        plugins.install(packageName, file).getMethod(use).invoke(null)
        (LogBuffer.getSnapshot() - before).map { it.message }.filter { "Plugin Security: Blocked" in it }
    }

    fun failuresWhenTrusted(folder: File, packageName: String, file: String): List<String> =
        CompiledPlugins(folder).use { it.load(it.transformed(it.jarOf(packageName)), "$packageName.$file", isTrusted = true).failures() }

    /** Functions of a trusted plugin that failed: what is refused above must work there. */
    fun closedToTrusted(folder: File, packageName: String, file: String): List<String> = CompiledPlugins(folder).use { plugins ->
        val plugin = plugins.load(plugins.transformed(plugins.jarOf(packageName)), "$packageName.$file", isTrusted = true)
        plugin.functions().mapNotNull { way ->
            val answer = runCatching { way.invoke(null) }
            if (answer.isSuccess && answer.getOrNull() != null) null else "${way.name}: ${answer.exceptionOrNull()?.cause}"
        }
    }

    /** The answers of an untrusted or a trusted plugin that calls [address]. */
    fun callsTo(folder: File, address: String, packageName: String, file: String, isTrusted: Boolean): List<String> =
        CompiledPlugins(folder, address).use { plugins ->
            if (!isTrusted) return plugins.install(packageName, file).waysLeftOpen()
            val plugin = plugins.load(plugins.transformed(plugins.jarOf(packageName)), "$packageName.$file", isTrusted = true)
            plugin.functions().map { way -> "${way.name}: ${runCatching { way.invoke(null) }.getOrElse { it.cause }}" }
        }

    fun names(folder: File, packageName: String, file: String): List<String> =
        CompiledPlugins(folder).use { plugins -> plugins.load(plugins.jarOf(packageName), "$packageName.$file").functions().map { it.name } }

    /** Has Jackson find [name] in an untrusted plugin that has a class of that name; gives the class's own name for itself. */
    fun foundByName(folder: File, name: String): List<String> = CompiledPlugins(folder).use { plugins ->
        val jar = SyntheticJar.write(folder, "named", SyntheticClass("org/madeup/Named"))
        val loader = plugins.load(jar, "org.madeup.Named").classLoader
        val types = com.fasterxml.jackson.databind.ObjectMapper().typeFactory.withClassLoader(loader)
        listOf(runCatching { types.findClass(name).name }.getOrElse { it.toString() })
    }

    /**
     * Two plugins with names of their own keep files at the same time on several threads; gives what went
     * wrong, and what lies in another folder than the plugin's own.
     */
    fun foldersTogether(folder: File, packageName: String, file: String): List<String> = CompiledPlugins(folder).use { plugins ->
        val names = listOf("One", "Two")
        val jar = plugins.transformed(plugins.jarOf(packageName))
        val made = names.map { name -> plugins.load(jar, "$packageName.$file").also { ExtensionLoader.classLoaders[it.classLoader] = name } }
        val start = java.util.concurrent.CountDownLatch(1)
        val wrong = java.util.concurrent.ConcurrentLinkedQueue<String>()
        // Each thread its own function: they work in folders of different names.
        val ways = listOf("textAndBytes", "listing", "streams", "json")
        val threads = made.flatMap { plugin -> ways.map { way -> plugin.getMethod(way) } }.map { way ->
            Thread {
                start.await()
                repeat(5) { if (runCatching { way.invoke(null) }.getOrNull() != true) wrong += way.name }
            }.apply { start() }
        }
        start.countDown()
        threads.forEach { it.join() }
        val roots = names.map { PluginFileSecurityStub.getStorageRootForPlugin(it) }
        for (root in roots) if (root.listFiles().orEmpty().size != ways.size) wrong += "$root has ${root.list()?.toList()}"
        val elsewhere = File(folder, "app").walk().filter { it.isFile && roots.none(it.canonicalFile::startsWith) }
        wrong.toList() + elsewhere.map { it.path }
    }

    /** Several threads ask an untrusted and a trusted plugin the same at the same time; gives the wrong answers. */
    fun askedTogether(folder: File, packageName: String, file: String, function: String): List<String> = CompiledPlugins(folder).use { plugins ->
        val jar = plugins.transformed(plugins.jarOf(packageName))
        val ways = listOf(true, false).map { it to plugins.load(jar, "$packageName.$file", isTrusted = it).getMethod(function) }
        val start = java.util.concurrent.CountDownLatch(1)
        val wrong = java.util.concurrent.ConcurrentLinkedQueue<String>()
        val threads = (0 until 8).map { number ->
            val (isTrusted, way) = ways[number % 2]
            Thread {
                start.await()
                repeat(200) {
                    val answer = runCatching { way.invoke(null) }
                    val expected = if (isTrusted) answer.getOrNull() != null else isRefusal(answer.exceptionOrNull())
                    if (!expected) wrong += "trusted=$isTrusted: ${answer.exceptionOrNull()?.cause ?: answer.getOrNull()}"
                }
            }.apply { start() }
        }
        start.countDown()
        threads.forEach { it.join() }
        wrong.toList()
    }
}
