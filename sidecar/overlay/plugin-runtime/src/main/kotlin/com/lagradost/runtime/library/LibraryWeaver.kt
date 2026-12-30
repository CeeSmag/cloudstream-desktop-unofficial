package com.lagradost.runtime.library

import org.objectweb.asm.ClassReader
import org.objectweb.asm.ClassWriter
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import org.objectweb.asm.tree.ClassNode
import org.objectweb.asm.tree.InsnList
import org.objectweb.asm.tree.InsnNode
import org.objectweb.asm.tree.MethodInsnNode
import org.objectweb.asm.tree.MethodNode
import org.objectweb.asm.tree.VarInsnNode

/**
 * Adds the calls of [LibraryCallGuard] to one library class. The library's own instructions stay where
 * they are, and what is added has no branches, so the class keeps its stack frames. Stateless.
 */
internal object LibraryWeaver {

    private val GUARD = Type.getInternalName(LibraryCallGuard::class.java)
    private const val REFLECT = "java/lang/reflect/"

    /** @throws IllegalStateException when the class is not what was reviewed: a newer library, say */
    fun weave(bytes: ByteArray, plan: GuardedClass): ByteArray {
        val reader = ClassReader(bytes)
        val type = ClassNode().also { reader.accept(it, 0) }
        for (entry in plan.entries) guardEntry(type, entry)
        val guardedCalls = if (plan.isGuardedByCall) type.methods.sumOf(::guardCalls) else 0
        check(guardedCalls > 0 || !plan.isGuardedByCall) { "${type.name} no longer has a call to guard" }
        return ClassWriter(reader, ClassWriter.COMPUTE_MAXS).also { type.accept(it) }.toByteArray()
    }

    private fun guardEntry(type: ClassNode, entry: EntryGuard) {
        val method = type.methods.singleOrNull { it.name + it.desc == entry.method }
        checkNotNull(method) { "${type.name} no longer has ${entry.method}" }
        val first = if (method.access and Opcodes.ACC_STATIC == 0) 1 else 0
        val arguments = Type.getArgumentTypes(method.desc)
        val slot = first + arguments.take(entry.argument).sumOf { it.size }
        val guard = InsnList().apply {
            add(VarInsnNode(Opcodes.ALOAD, slot))
            add(guardCall(entry.guard, "(${arguments[entry.argument].descriptor})V"))
        }
        method.instructions.insert(guard)
    }

    /** Puts a check in front of each reflective call and has addresses opened by the guard. */
    private fun guardCalls(method: MethodNode): Int {
        val calls = method.instructions.filterIsInstance<MethodInsnNode>()
        return calls.count { call -> checkBefore(method, call) || replace(method, call) }
    }

    private fun checkBefore(method: MethodNode, call: MethodInsnNode): Boolean {
        val judged = when {
            call.owner == REFLECT + "Method" && call.name == "invoke" -> "Ljava/lang/reflect/Member;"
            call.owner == REFLECT + "Constructor" && call.name == "newInstance" -> "Ljava/lang/reflect/Member;"
            call.owner == REFLECT + "Field" && isAccess(call) -> "Ljava/lang/reflect/Member;"
            call.owner == "java/lang/Class" && call.name == "newInstance" -> "Ljava/lang/Class;"
            else -> return false
        }
        // The member lies below the arguments, which move to variables of their own for a moment.
        var slot = method.maxLocals
        val arguments = Type.getArgumentTypes(call.desc).map { type -> (type to slot).also { slot += type.size } }
        method.maxLocals = slot
        val check = InsnList().apply {
            for ((type, variable) in arguments.reversed()) add(VarInsnNode(type.getOpcode(Opcodes.ISTORE), variable))
            add(InsnNode(Opcodes.DUP))
            add(guardCall("check", "($judged)V"))
            for ((type, variable) in arguments) add(VarInsnNode(type.getOpcode(Opcodes.ILOAD), variable))
        }
        method.instructions.insertBefore(call, check)
        return true
    }

    /** `get`, `set`, `getInt`, `setInt`...: the ones that take the object; the rest only describes. */
    private fun isAccess(call: MethodInsnNode) =
        (call.name.startsWith("get") || call.name.startsWith("set")) && call.desc.startsWith("(Ljava/lang/Object;")

    private fun replace(method: MethodNode, call: MethodInsnNode): Boolean {
        val descriptor = when {
            call.owner == "java/net/URL" && call.name == "openStream" -> "(Ljava/net/URL;)Ljava/io/InputStream;"
            call.owner == "java/net/InetAddress" && call.name == "getByName" -> call.desc
            else -> return false
        }
        method.instructions.set(call, guardCall(call.name, descriptor))
        return true
    }

    private fun guardCall(name: String, descriptor: String) = MethodInsnNode(Opcodes.INVOKESTATIC, GUARD, name, descriptor, false)
}
