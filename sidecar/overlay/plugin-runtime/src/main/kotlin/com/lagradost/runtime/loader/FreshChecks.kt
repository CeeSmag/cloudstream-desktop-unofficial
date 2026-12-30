package com.lagradost.runtime.loader

import com.lagradost.runtime.security.FileRules
import org.objectweb.asm.Handle
import org.objectweb.asm.Label
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes

/**
 * Remembers which values on top of the stack have just been through a check of [FileRules]. The loader
 * runs the rewriter over what it made of the JAR already, and a second check would ask the disk again.
 *
 * Only an unbroken run of loaded locals and checks counts, the way [FileCallRewriter] writes them. Any
 * other instruction ends it, and so does a label: a jump could come in there with other values.
 * Not shared between threads (one per method).
 */
internal class FreshChecks : MethodVisitor(Opcodes.ASM9) {

    /** The check of each value, the topmost last, or `null` when it was only loaded. */
    private val values = ArrayList<String?>()

    fun andThen(next: MethodVisitor): MethodVisitor = also { mv = next }

    /** Whether the topmost values are those that [checks] would make of them. */
    fun hold(checks: List<FileRules.Check?>): Boolean {
        val top = values.takeLast(checks.size)
        return top.size == checks.size && top.zip(checks).all { (done, needed) -> needed == null || done == needed.function }
    }

    /** Whether the topmost value is a path one of the makers of paths gave. */
    fun holdPath(): Boolean = values.lastOrNull() in FileCallRewriter.PATH_CHECKS

    override fun visitMethodInsn(opcode: Int, owner: String, name: String, descriptor: String, isInterface: Boolean) {
        super.visitMethodInsn(opcode, owner, name, descriptor, isInterface)
        val isOfOneValue = owner == FileRules.STUB && FileRules.Check.entries.any { it.function == name && it.descriptor == descriptor }
        if (isOfOneValue) values.removeLastOrNull() else values.clear()
        if (isOfOneValue || owner == FileRules.STUB && name in FileCallRewriter.PATH_CHECKS) values += name
    }

    override fun visitVarInsn(opcode: Int, varIndex: Int) {
        if (opcode in Opcodes.ILOAD..Opcodes.ALOAD) values += null else values.clear()
        super.visitVarInsn(opcode, varIndex)
    }

    override fun visitLabel(label: Label) = ended { super.visitLabel(label) }

    override fun visitInsn(opcode: Int) = ended { super.visitInsn(opcode) }

    override fun visitIntInsn(opcode: Int, operand: Int) = ended { super.visitIntInsn(opcode, operand) }

    override fun visitTypeInsn(opcode: Int, type: String) = ended { super.visitTypeInsn(opcode, type) }

    override fun visitFieldInsn(opcode: Int, owner: String, name: String, descriptor: String) =
        ended { super.visitFieldInsn(opcode, owner, name, descriptor) }

    override fun visitInvokeDynamicInsn(name: String, descriptor: String, bootstrap: Handle, vararg arguments: Any?) =
        ended { super.visitInvokeDynamicInsn(name, descriptor, bootstrap, *arguments) }

    override fun visitJumpInsn(opcode: Int, label: Label) = ended { super.visitJumpInsn(opcode, label) }

    override fun visitLdcInsn(value: Any) = ended { super.visitLdcInsn(value) }

    override fun visitIincInsn(varIndex: Int, increment: Int) = ended { super.visitIincInsn(varIndex, increment) }

    override fun visitTableSwitchInsn(min: Int, max: Int, default: Label, vararg labels: Label) =
        ended { super.visitTableSwitchInsn(min, max, default, *labels) }

    override fun visitLookupSwitchInsn(default: Label, keys: IntArray, labels: Array<out Label>) =
        ended { super.visitLookupSwitchInsn(default, keys, labels) }

    override fun visitMultiANewArrayInsn(descriptor: String, dimensions: Int) = ended { super.visitMultiANewArrayInsn(descriptor, dimensions) }

    private inline fun ended(visit: () -> Unit) {
        values.clear()
        visit()
    }
}
