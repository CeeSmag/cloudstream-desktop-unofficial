package com.lagradost.runtime.loader

import com.lagradost.runtime.security.CallRewrites
import com.lagradost.runtime.security.ClosedClasses
import com.lagradost.runtime.security.GuardedMemberPolicy
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.PluginSecurityPolicy
import org.objectweb.asm.ClassReader
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import java.lang.reflect.Modifier
import java.util.Optional
import java.util.concurrent.ConcurrentHashMap

/**
 * Which guarded member a call reaches when it names a subclass of the type that has it: the JVM
 * finds `TimeZone.getDefault` behind `SimpleTimeZone.getDefault()`, and behind a plugin's own
 * subclass as well.
 *
 * [pluginClass] gives the bytes of a class of the plugin, by internal name, or `null`. What is read
 * once is kept; safe to use from several threads (a class read twice gives the same answer).
 */
internal class CallTargets(private val library: ClassLoader, private val pluginClass: (String) -> ByteArray?) {

    private class Shape(val superName: String?, val members: Set<String>, val isOfPlugin: Boolean)

    private val shapes = ConcurrentHashMap<String, Optional<Shape>>()

    /** [ref] with the owner that has the member, when that is a guarded one; otherwise [ref] itself. */
    fun of(ref: MemberRef): MemberRef {
        val owners = inherited[ref.name + ref.descriptor] ?: return ref
        return if (ref.owner in owners) ref else guardedAncestor(ref, owners)?.let { ref.copy(owner = it) } ?: ref
    }

    /** Whether a call of [ref] stays in the plugin's code; what its classes inherit from a library is the library's. */
    fun isOwnMember(ref: MemberRef): Boolean {
        val declaring = generateSequence(shapeOf(ref.owner)) { shape -> shape.superName?.let(::shapeOf) }
            .takeWhile { it.isOfPlugin }
            .firstOrNull { ref.name + ref.descriptor in it.members }
        return declaring != null
    }

    /**
     * Whether a call of [ref], or a use of that field, gives a library or gets from it an object of a class
     * closed to plugins. The JVM lets a plugin pass one on without its name, to where it acts.
     */
    fun handlesClosedType(ref: MemberRef): Boolean {
        if (!ClosedClasses.isNamedIn(ref.descriptor)) return false
        return if (ref.descriptor.startsWith("(")) !isOwnMember(ref) else !isLoadedFromPlugin(ref.owner)
    }

    /** `false` for a copy of a library that a plugin brings along: the program's is used instead. */
    fun isLoadedFromPlugin(className: String): Boolean = shapeOf(className)?.isOfPlugin == true

    private fun guardedAncestor(ref: MemberRef, owners: Set<String>): String? {
        val member = ref.name + ref.descriptor
        var shape = shapeOf(ref.owner)
        while (shape != null) {
            if (member in shape.members) return null
            val above = shape.superName ?: return null
            if (above in owners) return above
            shape = shapeOf(above)
        }
        return null
    }

    /** A class in the plugin's JAR with the name of one of the program's that is open to it is never loaded. */
    private fun shapeOf(name: String): Shape? = shapes.getOrPut(name) {
        val isOpen = PluginSecurityPolicy.isClassAllowed(name.replace('/', '.'))
        val ofLibrary = if (isOpen) shapeInLibrary(name) else null
        Optional.ofNullable(ofLibrary ?: pluginClass(name)?.let(::shapeOfBytes) ?: shapeInLibrary(name))
    }.orElse(null)

    private fun shapeOfBytes(bytes: ByteArray): Shape {
        val members = HashSet<String>()
        val reader = ClassReader(bytes)
        reader.accept(
            object : ClassVisitor(Opcodes.ASM9) {
                override fun visitMethod(access: Int, name: String, descriptor: String, signature: String?, exceptions: Array<out String>?): MethodVisitor? {
                    members += name + descriptor
                    return null
                }
            },
            ClassReader.SKIP_CODE or ClassReader.SKIP_DEBUG,
        )
        return Shape(reader.superName, members, isOfPlugin = true)
    }

    private fun shapeInLibrary(name: String): Shape? = try {
        val type = Class.forName(name.replace('/', '.'), false, library)
        Shape(type.superclass?.let(Type::getInternalName), type.declaredMethods.map { it.name + Type.getMethodDescriptor(it) }.toSet(), isOfPlugin = false)
    } catch (_: ClassNotFoundException) {
        null
    } catch (_: LinkageError) {
        null
    }

    companion object {
        /** Name and descriptor of each replaced member a subclass inherits -> the types that have it. */
        private val inherited: Map<String, Set<String>> by lazy {
            val redirected = CallRewrites.all().keys + GuardedMemberPolicy.allRedirects().keys
            val open = redirected.map { it.owner }.distinct().filter(::canBeExtended).toSet()
            redirected.filter { it.owner in open && it.name != "<init>" }
                .groupBy({ it.name + it.descriptor }, { it.owner }).mapValues { it.value.toSet() }
        }

        /** A type that is not here is not on this class path either, so nothing can extend it. */
        private fun canBeExtended(owner: String): Boolean = try {
            val type = Class.forName(owner.replace('/', '.'), false, CallTargets::class.java.classLoader)
            !type.isInterface && !Modifier.isFinal(type.modifiers)
        } catch (_: ClassNotFoundException) {
            false
        }
    }
}
