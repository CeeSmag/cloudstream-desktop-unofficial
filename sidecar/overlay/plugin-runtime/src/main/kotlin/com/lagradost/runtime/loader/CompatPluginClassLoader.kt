package com.lagradost.runtime.loader

import org.objectweb.asm.ClassReader
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.ClassWriter
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import java.io.File
import java.net.URL
import java.net.URLClassLoader
import java.util.concurrent.ConcurrentHashMap
import java.util.zip.ZipFile

/**
 * A URLClassLoader that applies backwards-compatibility and sandbox security patches to plugin
 * bytecode at class-load time, so it works regardless of whether the jar is cached or freshly converted.
 */
class CompatPluginClassLoader(urls: Array<URL>, parent: ClassLoader) : URLClassLoader(urls, parent) {

    /** Whether the viewer trusts this plugin; one without the sandbox's parent loader is not trusted. */
    internal val isTrusted: Boolean = (parent as? SafePluginClassLoader)?.isTrusted == true

    init {
        if (!isTrusted) PluginTrust.noteUntrustedPlugin()
    }

    private var jarZip: ZipFile? = try {
        urls.firstOrNull()?.let { u ->
            if (u.protocol.equals("file", ignoreCase = true)) {
                ZipFile(File(u.toURI()))
            } else {
                null
            }
        }
    } catch (_: Throwable) {
        null
    }

    private val targets = CallTargets(CompatPluginClassLoader::class.java.classLoader) { name ->
        try {
            readClassBytes(name.replace('/', '.'))
        } catch (_: ClassNotFoundException) {
            null
        }
    }

    override fun close() {
        try {
            jarZip?.close()
        } catch (_: Throwable) {}
        jarZip = null
        super.close()
    }

    override fun findClass(name: String): Class<*> {
        synchronized(getClassLoadingLock(name)) {
            val loaded = findLoadedClass(name)
            if (loaded != null) return loaded

            return try {
                val bytes = readClassBytes(name)
                val patched = patchClassBytes(bytes, parent, targets)
                defineClass(name, patched, 0, patched.size)
            } catch (e: LinkageError) {
                findLoadedClass(name) ?: try {
                    Class.forName(name, false, this)
                } catch (_: Throwable) {
                    throw e
                }
            }
        }
    }

    /**
     * Only an entry of exactly that name counts, as for the verifier. Asked for `A.class`, a zip also gives
     * the folder `A.class/`, whose bytes nobody has looked at, and a jar one of another Java version.
     */
    private fun readClassBytes(name: String): ByteArray {
        val path = name.replace('.', '/') + ".class"
        val zip = jarZip
        return if (zip != null) {
            val entry = zip.getEntry(path)?.takeIf { it.name == path } ?: throw ClassNotFoundException(name)
            zip.getInputStream(entry).use { it.readBytes() }
        } else {
            val url = findResource(path) ?: throw ClassNotFoundException(name)
            val conn = url.openConnection()
            conn.useCaches = false
            conn.getInputStream().use { it.readBytes() }
        }
    }

    companion object {
        init {
            registerAsParallelCapable()
        }

        /**
         * Remaps sockets/threads and applies sandbox call rewrites. Failures refuse the class
         * instead of loading the original unpatched bytes.
         */
        fun patchClassBytes(bytes: ByteArray, runtimeLoader: ClassLoader): ByteArray =
            patchClassBytes(bytes, runtimeLoader, CallTargets(CompatPluginClassLoader::class.java.classLoader) { null })

        private fun patchClassBytes(bytes: ByteArray, runtimeLoader: ClassLoader, targets: CallTargets): ByteArray {
            try {
                val remapped = RawSocketRemapper.remap(bytes)
                val reader = ClassReader(remapped)
                val writer = SafeComputeClassWriter(
                    reader = null,
                    flags = ClassWriter.COMPUTE_FRAMES or ClassWriter.COMPUTE_MAXS,
                    classLoader = runtimeLoader,
                )
                val isTrusted = (runtimeLoader as? SafePluginClassLoader)?.isTrusted == true
                val guarded = if (isTrusted) writer else MemberGuardVisitor(writer, targets)
                val rewriter = { next: ClassVisitor -> CoroutineNames(PluginCallRewriter(next, targets), runtimeLoader) }
                reader.accept(HandleBridges(rewriter(guarded), rewriter), ClassReader.SKIP_FRAMES)
                return writer.toByteArray()
            } catch (error: Exception) {
                throw SecurityException(
                    "refusing to load unpatched plugin class bytecode: ${error.message}",
                    error,
                )
            }
        }
    }

    /** Names of coroutine internals that changed between library versions; the rewrites are elsewhere. */
    private class CoroutineNames(cv: ClassVisitor, private val runtimeLoader: ClassLoader) :
        ClassVisitor(Opcodes.ASM9, cv) {
        override fun visitMethod(
            access: Int,
            name: String,
            descriptor: String?,
            signature: String?,
            exceptions: Array<out String>?,
        ): MethodVisitor {
            val mv = super.visitMethod(access, name, descriptor, signature, exceptions)
            return CompatMethodVisitor(mv, runtimeLoader)
        }
    }

    private class CompatMethodVisitor(mv: MethodVisitor, private val runtimeLoader: ClassLoader) :
        MethodVisitor(Opcodes.ASM9, mv) {

        override fun visitMethodInsn(
            opcode: Int,
            owner: String,
            name: String,
            descriptor: String,
            isInterface: Boolean,
        ) {
            if (owner.startsWith("kotlinx/coroutines/") && looksMangled(name)) {
                val resolvedName = CoroutinesMethodResolver.resolve(owner, name, runtimeLoader)
                if (resolvedName != name) {
                    super.visitMethodInsn(opcode, owner, resolvedName, descriptor, isInterface)
                    return
                }
            }
            super.visitMethodInsn(opcode, owner, name, descriptor, isInterface)
        }

        private fun looksMangled(name: String): Boolean {
            val idx = name.lastIndexOf('_')
            if (idx < 1) return false
            val suffix = name.substring(idx + 1)
            return suffix.length >= 6 && suffix.all { it.isLetterOrDigit() }
        }
    }

    private object CoroutinesMethodResolver {
        private val cache = ConcurrentHashMap<String, String>()

        fun resolve(owner: String, mangledName: String, loader: ClassLoader): String {
            val key = "$owner.$mangledName"
            return cache.getOrPut(key) { findCurrentName(owner, mangledName, loader) }
        }

        private fun findCurrentName(owner: String, mangledName: String, loader: ClassLoader): String {
            return try {
                val className = owner.replace('/', '.')
                val clazz = Class.forName(className, false, loader)
                val methods = clazz.declaredMethods
                if (methods.any { it.name == mangledName }) return mangledName
                val baseName = mangledName.substringBeforeLast('_')
                val candidate = methods.firstOrNull { m ->
                    m.name == baseName || m.name.startsWith("${baseName}_")
                }
                candidate?.name ?: mangledName
            } catch (_: Exception) {
                mangledName
            }
        }
    }
}
