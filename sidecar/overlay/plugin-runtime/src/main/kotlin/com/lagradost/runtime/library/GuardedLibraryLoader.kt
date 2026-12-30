package com.lagradost.runtime.library

import java.io.File
import java.lang.reflect.InvocationTargetException
import java.net.URL
import java.net.URLClassLoader
import java.util.function.UnaryOperator

/**
 * Loads the program once more, with the guards of [LibraryGuards] put into the libraries as they load.
 *
 * The sidecar starts itself inside one of these before it does anything else. That way there is no
 * moment in which a library is in use without its guard, and only what is really used costs anything.
 * A guarded class that is not what was reviewed does not load at all. Loads in parallel like the
 * JVM's own loaders. (Only the plainest functions of Kotlin are used here: this class runs outside.)
 */
class GuardedLibraryLoader private constructor(classPath: Array<URL>) : URLClassLoader(classPath, getPlatformClassLoader()) {

    @Volatile
    private var weavers: Map<String, UnaryOperator<ByteArray>> = java.util.Map.of()

    /** The guards come from the copy of [LibraryGuards] in here, which must not have touched a library yet. */
    private fun guard() {
        @Suppress("UNCHECKED_CAST")
        val found = loadClass(LibraryGuards::class.java.name).getMethod("weavers").invoke(null) as Map<String, UnaryOperator<ByteArray>>
        for (name in found.keys) check(findLoadedClass(name) == null) { "$name was loaded before its guard" }
        weavers = found
    }

    /** Runs the static function [function] of [type] in here, on this thread. */
    fun run(type: String, function: String) {
        val thread = Thread.currentThread()
        val outside = thread.contextClassLoader
        thread.contextClassLoader = this
        try {
            loadClass(type).getMethod(function).invoke(null)
        } catch (failure: InvocationTargetException) {
            throw failure.targetException
        } finally {
            thread.contextClassLoader = outside
        }
    }

    override fun findClass(name: String): Class<*> {
        val weaver = weavers[name] ?: return super.findClass(name)
        val original = getResourceAsStream(name.replace('.', '/') + ".class") ?: throw ClassNotFoundException(name)
        val guarded = try {
            weaver.apply(original.use { it.readAllBytes() })
        } catch (changed: IllegalStateException) {
            throw ClassNotFoundException("$name could not be guarded", changed)
        }
        return defineClass(name, guarded, 0, guarded.size)
    }

    companion object {
        init {
            registerAsParallelCapable()
        }

        /** @throws Exception when the guards cannot be set; nothing has been started then */
        fun ofThisProgram(): GuardedLibraryLoader {
            val places = java.util.ArrayList<URL>()
            val paths = java.util.StringTokenizer(System.getProperty("java.class.path"), File.pathSeparator)
            while (paths.hasMoreTokens()) places.add(File(paths.nextToken()).toURI().toURL())
            val loader = GuardedLibraryLoader(places.toTypedArray())
            try {
                loader.guard()
            } catch (failure: Throwable) {
                loader.close()
                throw failure
            }
            return loader
        }
    }
}
