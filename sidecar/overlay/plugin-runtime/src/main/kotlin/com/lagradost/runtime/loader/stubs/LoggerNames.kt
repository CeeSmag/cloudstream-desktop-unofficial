package com.lagradost.runtime.loader.stubs

import com.lagradost.runtime.security.PluginSecurityPolicy

/** Whose logger a name of `java.util.logging` stands for. Pure, no state. */
internal object LoggerNames {

    /** Libraries whose classes plugins cannot name, but that log. */
    private val CLOSED_LIBRARIES = listOf("org.conscrypt.", "org.slf4j.", "org.sqlite.", "org.objectweb.", "com.googlecode.", "sidecar.")

    /**
     * Whether a plugin may change the logger: one without a name is its own, and a named one when neither
     * the app nor a library has loggers of that name, below it or above it.
     */
    fun isFree(name: String?): Boolean {
        if (name == null) return true
        val asPackage = "$name."
        return name.isNotEmpty() && (PluginSecurityPolicy.PROGRAM_PACKAGES + CLOSED_LIBRARIES).none { it.startsWith(asPackage) || asPackage.startsWith(it) }
    }
}
