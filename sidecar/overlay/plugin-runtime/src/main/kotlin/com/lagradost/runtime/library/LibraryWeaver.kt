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

    /** In an [EntryGuard]: the object the method is called on, instead of one of its arguments. */
    const val THIS = -1

    private val GUARD = Type.getInternalName(LibraryCallGuard::class.java)
    private const val REFLECT = "java/lang/reflect/"
    private val MEMBER_CHECK = Check("check", "Ljava/lang/reflect/Member;")
    private val NAME_CHECK = Check("checkName", "Ljava/lang/String;", isOfArgument = true)

    /** @throws IllegalStateException when the class is not what was reviewed: a newer library, say */
    fun weave(bytes: ByteArray, plan: GuardedClass): ByteArray {
        val reader = ClassReader(bytes)
        val type = ClassNode().also { reader.accept(it, 0) }
        for (entry in plan.entries) guardEntry(type, entry)
        val guardedCalls = if (plan.isGuardedByCall) type.methods.filter { it.name != plan.ownCalls }.sumOf { guardCalls(it, plan.rule) } else 0
        check(guardedCalls > 0 || !plan.isGuardedByCall) { "${type.name} no longer has a call to guard" }
        return ClassWriter(reader, ClassWriter.COMPUTE_MAXS).also { type.accept(it) }.toByteArray()
    }

    private fun guardEntry(type: ClassNode, entry: EntryGuard) {
        val method = type.methods.singleOrNull { it.name + it.desc == entry.method }
        checkNotNull(method) { "${type.name} no longer has ${entry.method}" }
        val first = if (method.access and Opcodes.ACC_STATIC == 0) 1 else 0
        val arguments = Type.getArgumentTypes(method.desc)
        val slot = if (entry.argument == THIS) 0 else first + arguments.take(entry.argument).sumOf { it.size }
        val judged = if (entry.argument == THIS) Type.getObjectType(type.name) else arguments[entry.argument]
        val guard = InsnList().apply {
            add(VarInsnNode(Opcodes.ALOAD, slot))
            add(guardCall(entry.guard, "(${judged.descriptor})V"))
        }
        method.instructions.insert(guard)
    }

    /**
     * Puts a check in front of each reflective call and each search for a class by name, and has addresses
     * opened by the guard. [rule] is added to the names of the checks.
     */
    private fun guardCalls(method: MethodNode, rule: String): Int {
        val calls = method.instructions.filterIsInstance<MethodInsnNode>()
        return calls.count { call ->
            val check = checkFor(call)
            if (check == null) replace(method, call) else true.also { insertBefore(method, call, check, rule) }
        }
    }

    /** `LibraryCallGuard.[guard]([type])` for the object a call is made on, or for its first argument. */
    private class Check(val guard: String, val type: String, val isOfArgument: Boolean = false)

    private fun checkFor(call: MethodInsnNode): Check? = when {
        call.owner == REFLECT + "Method" && call.name == "invoke" -> MEMBER_CHECK
        call.owner == REFLECT + "Constructor" && call.name == "newInstance" -> MEMBER_CHECK
        call.owner == REFLECT + "Field" && isAccess(call) -> MEMBER_CHECK
        call.owner == "java/lang/Class" && call.name == "newInstance" -> Check("check", "Ljava/lang/Class;")
        call.owner == "java/lang/Class" && call.name == "forName" || call.owner == "java/lang/ClassLoader" && call.name == "loadClass" -> NAME_CHECK
        // It looks the host up.
        call.owner == "java/net/InetSocketAddress" && call.desc == "(Ljava/lang/String;I)V" ->
            Check("checkHost", "Ljava/lang/String;", isOfArgument = true)
        else -> null
    }

    /** `get`, `set`, `getInt`, `setInt`...: the ones that take the object; the rest only describes. */
    private fun isAccess(call: MethodInsnNode) =
        (call.name.startsWith("get") || call.name.startsWith("set")) && call.desc.startsWith("(Ljava/lang/Object;")

    /** What is judged lies below the arguments, so these move to variables of their own for a moment. */
    private fun insertBefore(method: MethodNode, call: MethodInsnNode, check: Check, rule: String) {
        var slot = method.maxLocals
        val arguments = Type.getArgumentTypes(call.desc).map { type -> (type to slot).also { slot += type.size } }
        val added = InsnList().apply {
            for ((type, variable) in arguments.reversed()) add(VarInsnNode(type.getOpcode(Opcodes.ISTORE), variable))
            add(if (check.isOfArgument) VarInsnNode(Opcodes.ALOAD, method.maxLocals) else InsnNode(Opcodes.DUP))
            add(guardCall(check.guard + rule, "(${check.type})V"))
            for ((type, variable) in arguments) add(VarInsnNode(type.getOpcode(Opcodes.ILOAD), variable))
        }
        method.maxLocals = slot
        method.instructions.insertBefore(call, added)
    }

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
