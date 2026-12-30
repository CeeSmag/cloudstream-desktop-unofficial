package com.lagradost.runtime.loader

import com.lagradost.runtime.security.FileRules
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type

/**
 * Sends the paths and files that plugin code hands to the JDK or a library through the checks of
 * [FileRules], which keep them in the plugin's own folder. Stateless.
 */
internal object FileCallRewriter {

    private const val FILE = "java/io/File"
    private const val TEXT = "Ljava/lang/String;"

    /** What a `new File(...)` is made with -> the check that makes one path of it. */
    private val MAKERS = mapOf(
        "($TEXT)V" to "checkPath",
        "($TEXT$TEXT)V" to "checkChild",
        "(L$FILE;$TEXT)V" to "checkChild",
        "(Ljava/net/URI;)V" to "checkUri",
    )

    /** The checks that give the path a `File` may be made with. */
    val PATH_CHECKS: Set<String> = MAKERS.values.toSet()

    /** Emits the call with one checked path and returns `true` when [ref] makes a `File`. */
    fun tryRewrite(mv: MethodVisitor, opcode: Int, ref: MemberRef): Boolean {
        if (opcode != Opcodes.INVOKESPECIAL || ref.owner != FILE || ref.name != "<init>") return false
        val check = MAKERS[ref.descriptor] ?: return false
        mv.visitMethodInsn(Opcodes.INVOKESTATIC, FileRules.STUB, check, ref.descriptor.removeSuffix("V") + TEXT, false)
        mv.visitMethodInsn(Opcodes.INVOKESPECIAL, FILE, "<init>", "($TEXT)V", false)
        return true
    }

    /**
     * Emits the [checks] (one of them at least) of the arguments that are on the stack for a call of
     * [ref]. To get at them they are put into locals from [newLocal] and back.
     */
    fun checkArguments(mv: MethodVisitor, ref: MemberRef, checks: List<FileRules.Check?>, newLocal: (Type) -> Int) {
        val first = checks.indexOfFirst { it != null }
        val types = Type.getArgumentTypes(ref.descriptor)
        val locals = types.map { 0 }.toIntArray()
        for (at in types.lastIndex downTo first) {
            locals[at] = newLocal(types[at])
            mv.visitVarInsn(types[at].getOpcode(Opcodes.ISTORE), locals[at])
        }
        for (at in first..types.lastIndex) {
            mv.visitVarInsn(types[at].getOpcode(Opcodes.ILOAD), locals[at])
            val check = checks[at] ?: continue
            mv.visitMethodInsn(Opcodes.INVOKESTATIC, FileRules.STUB, check.function, check.descriptor, false)
        }
    }
}
