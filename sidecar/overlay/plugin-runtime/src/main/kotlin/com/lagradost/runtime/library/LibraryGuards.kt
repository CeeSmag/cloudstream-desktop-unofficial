package com.lagradost.runtime.library

import java.util.function.UnaryOperator

/**
 * The guard of `java.lang.reflect`, inside the libraries that plugins share with the app.
 *
 * A script engine or a JSON library calls constructors, methods and fields on behalf of whoever asks
 * it, so what a plugin may not do itself it could have done for it. There is one place all those ways
 * end in: the reflective call inside the library. Each one gets a check ([LibraryCallGuard]) in front
 * of it, in the classes of [GUARDED_PACKAGES], while [GuardedLibraryLoader] loads them.
 *
 * When the program does not run in that loader nothing is guaranteed, and [requireInstalled] refuses:
 * no untrusted plugin loads then. Stateless.
 */
object LibraryGuards {

    /** Name of each guarded class -> what puts its guards in. */
    @JvmStatic
    fun weavers(): Map<String, UnaryOperator<ByteArray>> {
        val weavers = HashMap<String, UnaryOperator<ByteArray>>()
        for (group in GUARDED_PACKAGES) for (type in group.classes) {
            weavers["${group.name}.${type.name}"] = UnaryOperator { LibraryWeaver.weave(it, type) }
        }
        return weavers
    }

    fun isInstalled(): Boolean = LibraryGuards::class.java.classLoader.javaClass.name == GuardedLibraryLoader::class.java.name

    /** @throws SecurityException when the libraries are not guarded */
    fun requireInstalled() {
        if (isInstalled()) return
        throw SecurityException("Plugin Security: the guards inside the shared libraries are not in place, so only trusted plugins can be loaded.")
    }
}
