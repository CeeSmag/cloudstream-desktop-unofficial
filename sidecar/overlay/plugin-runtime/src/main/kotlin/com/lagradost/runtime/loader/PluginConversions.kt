package com.lagradost.runtime.loader

import com.lagradost.common.platform.PlatformPaths
import java.io.File

/** Tells before a load whether it will have to convert the plugin first. Stateless. */
object PluginConversions {

    /** What [ExtensionLoader] adds to a plugin's name for its converted, or secured, JAR. */
    private val SUFFIXES = listOf("-jvm.jar", "-secure.jar")

    /** Whether there is a JAR of exactly these bytes, rewritten with the sandbox rules of this version. */
    fun isDone(plugin: File): Boolean {
        val digest = PluginJarStamp.digestOf(plugin)
        return SUFFIXES.map { File(PlatformPaths.pluginCacheDir, plugin.nameWithoutExtension + it) }
            .any { jar -> PluginJarStamp.matches(jar, digest) && runCatching { PluginBytecodeTransformer.isCurrent(jar) }.getOrDefault(false) }
    }
}
