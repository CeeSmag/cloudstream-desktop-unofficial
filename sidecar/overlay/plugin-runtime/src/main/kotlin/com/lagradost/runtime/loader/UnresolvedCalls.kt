package com.lagradost.runtime.loader

import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type

/**
 * Leaves out calls and fields of Android's UI that the desktop does not have ([ApiResolver] says
 * which): the arguments go, and nothing, zero or `null` takes the place of the answer. Also gives
 * members of Kotlin's value classes their real names back, which DEX conversion changed.
 */
internal class UnresolvedCalls(next: ClassVisitor, private val library: ClassLoader) : ClassVisitor(Opcodes.ASM9, next) {

    override fun visitMethod(access: Int, name: String, descriptor: String?, signature: String?, exceptions: Array<out String>?): MethodVisitor? {
        val next = super.visitMethod(access, realName(name), descriptor, signature, exceptions) ?: return null
        return Calls(next)
    }

    private inner class Calls(next: MethodVisitor) : MethodVisitor(Opcodes.ASM9, next) {
        override fun visitMethodInsn(opcode: Int, owner: String, name: String, descriptor: String, isInterface: Boolean) {
            if (!ApiResolver.isNeutralisedCall(library, owner, name, descriptor)) {
                super.visitMethodInsn(opcode, owner, realName(name), descriptor, isInterface)
                return
            }
            Type.getArgumentTypes(descriptor).reversed().forEach(::pop)
            if (opcode != Opcodes.INVOKESTATIC) super.visitInsn(Opcodes.POP)
            pushDefault(Type.getReturnType(descriptor))
        }

        override fun visitFieldInsn(opcode: Int, owner: String, name: String, descriptor: String) {
            if (!ApiResolver.isNeutralisedField(library, owner, name, descriptor)) {
                super.visitFieldInsn(opcode, owner, name, descriptor)
                return
            }
            val type = Type.getType(descriptor)
            if (opcode == Opcodes.PUTFIELD || opcode == Opcodes.PUTSTATIC) pop(type)
            if (opcode == Opcodes.PUTFIELD || opcode == Opcodes.GETFIELD) super.visitInsn(Opcodes.POP)
            if (opcode == Opcodes.GETFIELD || opcode == Opcodes.GETSTATIC) pushDefault(type)
        }

        private fun pop(type: Type) = super.visitInsn(if (type.size == 2) Opcodes.POP2 else Opcodes.POP)

        private fun pushDefault(type: Type) = when (type.sort) {
            Type.VOID -> Unit
            Type.FLOAT -> super.visitInsn(Opcodes.FCONST_0)
            Type.LONG -> super.visitInsn(Opcodes.LCONST_0)
            Type.DOUBLE -> super.visitInsn(Opcodes.DCONST_0)
            Type.ARRAY, Type.OBJECT -> super.visitInsn(Opcodes.ACONST_NULL)
            else -> super.visitInsn(Opcodes.ICONST_0)
        }
    }

    private fun realName(name: String): String = if (name in RENAMED) name.replace('_', '-') else name

    private companion object {
        val RENAMED = setOf(
            "constructor_impl", "box_impl", "unbox_impl", "isSuccess_impl", "isFailure_impl",
            "getOrNull_impl", "exceptionOrNull_impl",
        )
    }
}
