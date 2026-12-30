package com.lagradost.runtime.security

/**
 * Classes of otherwise open packages that untrusted plugins get no hold of, by name, by reflection or
 * through a library. Ordinary plugins have no use for them. Stateless and immutable.
 */
internal object ClosedClasses {

    private const val SCRIPTS = "org.mozilla.javascript."

    /** They define classes from bytes, which would never have passed the checks of plugin classes. */
    private val CLASS_DEFINERS = listOf(
        "DefiningClassLoader", "GeneratedClassLoader", "SecureCaller", "PolicySecurityController", "JavaAdapter", "optimizer.",
    ).map { SCRIPTS + it }

    /** They rebuild objects from bytes, or load further scripts from files and addresses. */
    private val SCRIPT_SOURCES = listOf("serialize.", "commonjs.").map { SCRIPTS + it }

    /** It has the system open an address, with whatever program belongs to it. */
    private const val ADDRESS_OPENER = "androidx.compose.ui.platform.DesktopUriHandler"

    /** They open files by path, past the check of the plugin's folder. */
    private val FILE_SYSTEMS = listOf("okio.internal.ResourceFileSystem")

    private val PREFIXES = CLASS_DEFINERS + SCRIPT_SOURCES + ADDRESS_OPENER + FILE_SYSTEMS

    fun isClosed(className: String): Boolean = PREFIXES.any { className.startsWith(it) }
}
