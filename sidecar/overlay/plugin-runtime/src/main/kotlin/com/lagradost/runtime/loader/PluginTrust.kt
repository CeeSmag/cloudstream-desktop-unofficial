package com.lagradost.runtime.loader

/**
 * Whether the plugin that is running right now is trusted by the viewer.
 *
 * A converted JAR is the same for trusted and untrusted plugins (trust can change later), so guards
 * that leave trusted plugins alone ask here. They ask only when they are about to refuse something:
 * the answer needs a walk of the stack. Out of reach for plugins (this package is blocked to them).
 */
internal object PluginTrust {

    private val walker = StackWalker.getInstance(StackWalker.Option.RETAIN_CLASS_REFERENCE)

    /** Set once and never cleared, so no lock is needed. */
    @Volatile
    private var untrustedPluginSeen = false

    fun noteUntrustedPlugin() {
        untrustedPluginSeen = true
    }

    /** Whether any plugin's code is on the stack of this thread. */
    fun isPluginRunning(): Boolean = walker.walk { frames ->
        frames.anyMatch { it.declaringClass.classLoader is CompatPluginClassLoader }
    }

    /**
     * The plugin whose code is nearest on the stack decides. With none there (a library runs what a
     * plugin gave it on another thread) only a process without any untrusted plugin is trusted.
     */
    fun callerIsTrusted(): Boolean {
        val nearest = walker.walk { frames ->
            frames.map { it.declaringClass.classLoader }.filter { it is CompatPluginClassLoader }.findFirst()
        }
        return nearest.map { (it as CompatPluginClassLoader).isTrusted }.orElseGet { !untrustedPluginSeen }
    }
}
