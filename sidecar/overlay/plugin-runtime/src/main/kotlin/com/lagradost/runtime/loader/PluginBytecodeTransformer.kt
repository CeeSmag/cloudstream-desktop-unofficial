package com.lagradost.runtime.loader

import com.lagradost.common.logging.AppLogger
import org.objectweb.asm.ClassReader
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.ClassWriter
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream

/**
 * Rewrites a converted plugin JAR once, before [com.lagradost.runtime.security.PluginSecurityVerifier]
 * reads it: raw sockets and threads, calls the desktop does not have ([UnresolvedCalls]), and every
 * call that goes to a stand-in ([PluginCallRewriter], [HandleBridges]).
 */
object PluginBytecodeTransformer {

    private const val MARKER = "META-INF/shadowui.version"

    /** A JAR read or written in the small pieces zip streams ask for costs a call of the system each. */
    private const val BUFFER_BYTES = 1 shl 16

    /** Whether [jar] was rewritten with the sandbox rules of this version. */
    fun isCurrent(jar: File): Boolean = ZipFile(jar).use { zip ->
        val marker = zip.getEntry(MARKER) ?: return false
        zip.getInputStream(marker).use { it.readBytes().decodeToString() } == ShadowUiTransform.VERSION
    }

    fun transform(jarFile: File, classLoader: ClassLoader? = null) {
        val tempFile = File(jarFile.absolutePath + ".tmp")
        val library = classLoader ?: PluginBytecodeTransformer::class.java.classLoader
        ZipFile(jarFile).use { original ->
            val targets = CallTargets(library) { name ->
                original.getEntry("$name.class")?.let { entry -> original.getInputStream(entry).use { it.readBytes() } }
            }
            copyRewritten(jarFile, tempFile) { rewritten(it, library, targets) }
        }
        Files.move(tempFile.toPath(), jarFile.toPath(), StandardCopyOption.REPLACE_EXISTING)
    }

    private fun copyRewritten(jarFile: File, tempFile: File, rewrite: (ByteArray) -> ByteArray) {
        ZipInputStream(FileInputStream(jarFile).buffered(BUFFER_BYTES)).use { input ->
            ZipOutputStream(FileOutputStream(tempFile).buffered(BUFFER_BYTES)).use { output ->
                generateSequence { input.nextEntry }.filter { it.name != MARKER }.forEach { entry ->
                    output.putNextEntry(ZipEntry(entry.name))
                    val bytes = input.readBytes()
                    output.write(if (entry.name.endsWith(".class")) rewrittenOrRefused(entry.name, bytes, tempFile, rewrite) else bytes)
                    output.closeEntry()
                }
                // Write ShadowUi transformer marker for automatic cache invalidation.
                // Bump [ShadowUiTransform.VERSION] when sandbox rewrites change so stale caches rebuild.
                output.putNextEntry(ZipEntry(MARKER))
                output.write(ShadowUiTransform.VERSION.toByteArray(Charsets.UTF_8))
                output.closeEntry()
            }
        }
    }

    private fun rewrittenOrRefused(name: String, bytes: ByteArray, tempFile: File, rewrite: (ByteArray) -> ByteArray): ByteArray = try {
        rewrite(bytes)
    } catch (t: Throwable) {
        tempFile.delete()
        AppLogger.e("Plugin Security: Failed to verify and transform bytecode for $name: ${t.message}", t)
        throw SecurityException(
            "Plugin Security: Failed to parse and verify bytecode for $name. Unverified or obfuscated bytecode cannot be loaded.",
            t,
        )
    }

    private fun rewritten(bytes: ByteArray, library: ClassLoader, targets: CallTargets): ByteArray {
        // Raw JDK sockets go to loopback / deny stubs before the other patches and before the verifier.
        val reader = ClassReader(RawSocketRemapper.remap(bytes))
        val writer = SafeComputeClassWriter(
            reader = null,
            flags = ClassWriter.COMPUTE_FRAMES or ClassWriter.COMPUTE_MAXS,
            classLoader = library,
        )
        val rewriter = { next: ClassVisitor -> UnresolvedCalls(PluginCallRewriter(next, targets), library) }
        reader.accept(HandleBridges(rewriter(writer), rewriter), ClassReader.SKIP_FRAMES)
        return writer.toByteArray()
    }
}
