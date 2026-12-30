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
    private val FILE_SYSTEMS = listOf(
        "okio.FileSystem", "okio.ForwardingFileSystem", "okio.ZipFileSystem", "okio.SystemFileSystem", "okio.JvmSystemFileSystem", "okio.NioSystemFileSystem", "okio.NioFileSystemWrappingFileSystem",
        "okio.internal.ResourceFileSystem", "okhttp3.internal.cache.DiskLruCache\$fileSystem\$1", "kotlin.io.path.", "kotlinx.io.files.",
        "com.android.dex.", "com.android.dx.", "com.android.multidex.",
    )

    /** It makes objects of the classes that a file names, with whatever class loader it is given. */
    private const val SERVICE_FINDER = "kotlinx.coroutines.internal.FastServiceLoader"

    /**
     * Of the JDK: a class loader, the tools (`jar` and others), log handlers that write files, connect
     * or are made by name, and parameters that name a file or a server to read from.
     */
    private val JDK = listOf(
        "java.security.SecureClassLoader", "java.util.spi.ToolProvider",
        "java.util.logging.FileHandler", "java.util.logging.LogManager", "java.util.logging.MemoryHandler", "java.util.logging.SocketHandler",
        "java.security.DomainLoadStoreParameter", "java.security.Policy", "java.security.URIParameter", "java.security.cert.LDAPCertStoreParameters",
    )

    private val PREFIXES = CLASS_DEFINERS + SCRIPT_SOURCES + ADDRESS_OPENER + SERVICE_FINDER + FILE_SYSTEMS + JDK

    private val INTERNAL_PREFIXES = PREFIXES.map { it.replace('.', '/') }

    fun isClosed(className: String): Boolean = PREFIXES.any { className.startsWith(it) }

    /** Whether one of them is among the types of a method's or field's [descriptor]. */
    fun isNamedIn(descriptor: String): Boolean {
        var type = descriptor.indexOf('L')
        while (type >= 0) {
            if (INTERNAL_PREFIXES.any { descriptor.startsWith(it, type + 1) }) return true
            val end = descriptor.indexOf(';', type)
            type = if (end < 0) -1 else descriptor.indexOf('L', end)
        }
        return false
    }
}
