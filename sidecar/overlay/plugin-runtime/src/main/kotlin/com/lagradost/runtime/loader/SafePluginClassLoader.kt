package com.lagradost.runtime.loader

class SafePluginClassLoader(parent: ClassLoader, internal val isTrusted: Boolean = false) : ClassLoader(parent) {
    private val ghostCache = java.util.concurrent.ConcurrentHashMap<String, Class<*>>()

    companion object {
        init {
            registerAsParallelCapable()
        }
    }

    override fun loadClass(name: String, resolve: Boolean): Class<*> {
        // Enforce Default Deny (Whitelist-Only) security policy
        val pluginName = ExtensionLoader.getCallingPluginName() ?: "Unknown Plugin"
        val hasSocketPerm = com.lagradost.runtime.permission.PluginPermissionAPI.hasPermission(pluginName, com.lagradost.runtime.permission.PluginPermission.NETWORK_SOCKETS) || com.lagradost.runtime.permission.PluginPermissionAPI.hasPermission(pluginName, name)

        if (com.lagradost.runtime.security.PluginSecurityPolicy.isClassAllowed(name, hasSocketPerm, isTrusted) ||
            com.lagradost.runtime.permission.PluginPermissionAPI.hasPermission(pluginName, name)
        ) {
            return try {
                super.loadClass(name, resolve)
            } catch (e: ClassNotFoundException) {
                // If the plugin requests an Android API that we haven't stubbed, generate a ghost stub.
                // Do NOT ghost-stub com.lagradost.* so plugin-defined classes in that package
                // can fall back to CompatPluginClassLoader to load from the plugin jar.
                if (name.startsWith("android.") || name.startsWith("androidx.") || name.startsWith("com.android.") || name.startsWith("com.google.")) {
                    generateGhostStub(name)
                } else {
                    throw e
                }
            }
        }

        // If the unwhitelisted class is a System/JDK/Host class, block it with a hard denial.
        if (com.lagradost.runtime.security.PluginSecurityPolicy.isSystemOrHostPackage(name)) {
            // Just as refused: the plugin's own jar is asked next, and the JVM lets nobody define a `java.` class.
            if (com.lagradost.runtime.security.PluginSecurityPolicy.isDeniedAsAbsent(name)) throw ClassNotFoundException(name)
            throw PluginSecurityDeniedException(
                name,
                "Plugin Security: Access to class '$name' is blocked by Default Deny policy.",
            )
        }

        // Otherwise it is an unlisted 3rd party or plugin-internal class:
        // throw ClassNotFoundException so CompatPluginClassLoader looks in the plugin's JAR
        throw ClassNotFoundException(name)
    }

    public override fun findLibrary(libname: String): String? {
        com.lagradost.common.logging.AppLogger.w("Plugin Security: Blocked native library load attempt for '$libname'")
        return null
    }

    private fun generateGhostStub(name: String): Class<*> = synchronized(getClassLoadingLock(name)) {
        val loaded = findLoadedClass(name)
        if (loaded != null) return loaded
        ghostCache[name]?.let { return it }

        println("[GhostStub] Dynamically generated stub for missing Android API: $name")

        val internalName = name.replace('.', '/')
        val cw = org.objectweb.asm.ClassWriter(0)

        // Heuristic to detect if it's supposed to be an interface or exception
        val isInterface = name.endsWith("Listener") || name.endsWith("Callback") || name.endsWith("Callbacks") || name.endsWith("Observer") || name.contains("\$On")
        val isException = name.endsWith("Exception") || name.endsWith("Error")

        val access = if (isInterface) {
            org.objectweb.asm.Opcodes.ACC_PUBLIC + org.objectweb.asm.Opcodes.ACC_ABSTRACT + org.objectweb.asm.Opcodes.ACC_INTERFACE
        } else {
            org.objectweb.asm.Opcodes.ACC_PUBLIC + org.objectweb.asm.Opcodes.ACC_SUPER
        }

        val superInternalName = if (isException) "java/lang/Exception" else "java/lang/Object"

        cw.visit(
            org.objectweb.asm.Opcodes.V1_8,
            access,
            internalName,
            null,
            superInternalName,
            null,
        )

        if (!isInterface) {
            // default constructor
            val mv1 = cw.visitMethod(org.objectweb.asm.Opcodes.ACC_PUBLIC, "<init>", "()V", null, null)
            mv1.visitCode()
            mv1.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 0)
            mv1.visitMethodInsn(org.objectweb.asm.Opcodes.INVOKESPECIAL, superInternalName, "<init>", "()V", false)
            mv1.visitInsn(org.objectweb.asm.Opcodes.RETURN)
            mv1.visitMaxs(1, 1)
            mv1.visitEnd()

            if (isException) {
                // constructor(String)
                val mvEx1 = cw.visitMethod(org.objectweb.asm.Opcodes.ACC_PUBLIC, "<init>", "(Ljava/lang/String;)V", null, null)
                mvEx1.visitCode()
                mvEx1.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 0)
                mvEx1.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 1)
                mvEx1.visitMethodInsn(org.objectweb.asm.Opcodes.INVOKESPECIAL, superInternalName, "<init>", "(Ljava/lang/String;)V", false)
                mvEx1.visitInsn(org.objectweb.asm.Opcodes.RETURN)
                mvEx1.visitMaxs(2, 2)
                mvEx1.visitEnd()

                // constructor(Throwable)
                val mvEx2 = cw.visitMethod(org.objectweb.asm.Opcodes.ACC_PUBLIC, "<init>", "(Ljava/lang/Throwable;)V", null, null)
                mvEx2.visitCode()
                mvEx2.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 0)
                mvEx2.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 1)
                mvEx2.visitMethodInsn(org.objectweb.asm.Opcodes.INVOKESPECIAL, superInternalName, "<init>", "(Ljava/lang/Throwable;)V", false)
                mvEx2.visitInsn(org.objectweb.asm.Opcodes.RETURN)
                mvEx2.visitMaxs(2, 2)
                mvEx2.visitEnd()
            }

            // constructor(Context)
            val mv2 = cw.visitMethod(org.objectweb.asm.Opcodes.ACC_PUBLIC, "<init>", "(Landroid/content/Context;)V", null, null)
            mv2.visitCode()
            mv2.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 0)
            mv2.visitMethodInsn(org.objectweb.asm.Opcodes.INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false)
            mv2.visitInsn(org.objectweb.asm.Opcodes.RETURN)
            mv2.visitMaxs(1, 2)
            mv2.visitEnd()

            // constructor(Context, AttributeSet)
            val mv3 = cw.visitMethod(org.objectweb.asm.Opcodes.ACC_PUBLIC, "<init>", "(Landroid/content/Context;Landroid/util/AttributeSet;)V", null, null)
            mv3.visitCode()
            mv3.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 0)
            mv3.visitMethodInsn(org.objectweb.asm.Opcodes.INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false)
            mv3.visitInsn(org.objectweb.asm.Opcodes.RETURN)
            mv3.visitMaxs(1, 3)
            mv3.visitEnd()

            // constructor(Context, AttributeSet, int)
            val mv4 = cw.visitMethod(org.objectweb.asm.Opcodes.ACC_PUBLIC, "<init>", "(Landroid/content/Context;Landroid/util/AttributeSet;I)V", null, null)
            mv4.visitCode()
            mv4.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 0)
            mv4.visitMethodInsn(org.objectweb.asm.Opcodes.INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false)
            mv4.visitInsn(org.objectweb.asm.Opcodes.RETURN)
            mv4.visitMaxs(1, 4)
            mv4.visitEnd()

            // constructor(int) - Used by ColorDrawable and similar resource-based constructors
            val mv5 = cw.visitMethod(org.objectweb.asm.Opcodes.ACC_PUBLIC, "<init>", "(I)V", null, null)
            mv5.visitCode()
            mv5.visitVarInsn(org.objectweb.asm.Opcodes.ALOAD, 0)
            mv5.visitMethodInsn(org.objectweb.asm.Opcodes.INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false)
            mv5.visitInsn(org.objectweb.asm.Opcodes.RETURN)
            mv5.visitMaxs(1, 2)
            mv5.visitEnd()
        }

        cw.visitEnd()

        val bytecode = cw.toByteArray()
        val clazz = try {
            defineClass(name, bytecode, 0, bytecode.size)
        } catch (e: LinkageError) {
            findLoadedClass(name) ?: ghostCache[name] ?: try {
                Class.forName(name, false, this)
            } catch (_: Throwable) {
                throw e
            }
        }
        ghostCache[name] = clazz
        return clazz
    }
}

/**
 * Thrown by [SafePluginClassLoader] when a plugin attempts to load a hard-denied JDK/host class
 * at runtime (non-bypassable even for trusted plugins).
 */
class PluginSecurityDeniedException(
    val blockedClass: String,
    message: String,
) : SecurityException(message)
