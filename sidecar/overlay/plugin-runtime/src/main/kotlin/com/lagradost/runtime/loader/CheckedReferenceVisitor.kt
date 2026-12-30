package com.lagradost.runtime.loader

import com.lagradost.runtime.security.KotlinReflectionPolicy
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes

/**
 * Gives a plugin's Kotlin references (`Foo::bar`, and the properties behind `by`) the checked base
 * classes of [KotlinReflectionPolicy.CHECKED_REFERENCES]. Those behave the same, except that the
 * member a reference stands for is judged before anything can be done with it by reflection.
 *
 * Only where such an object is made or extended is the class replaced (`new`, the constructor call
 * and the superclass). Everywhere else the library's type stays, of which the checked one is a
 * subclass, so signatures still match the library. Running it twice changes nothing.
 */
internal class CheckedReferenceVisitor(next: ClassVisitor) : ClassVisitor(Opcodes.ASM9, next) {

    override fun visit(
        version: Int,
        access: Int,
        name: String?,
        signature: String?,
        superName: String?,
        interfaces: Array<out String>?,
    ) {
        super.visit(version, access, name, signature, checked(superName), interfaces)
    }

    override fun visitMethod(
        access: Int,
        name: String?,
        descriptor: String?,
        signature: String?,
        exceptions: Array<out String>?,
    ): MethodVisitor? {
        val next = super.visitMethod(access, name, descriptor, signature, exceptions) ?: return null
        return object : MethodVisitor(Opcodes.ASM9, next) {
            override fun visitTypeInsn(opcode: Int, type: String?) {
                super.visitTypeInsn(opcode, if (opcode == Opcodes.NEW) checked(type) else type)
            }

            override fun visitMethodInsn(opcode: Int, owner: String?, name: String?, descriptor: String?, isInterface: Boolean) {
                super.visitMethodInsn(opcode, if (name == "<init>") checked(owner) else owner, name, descriptor, isInterface)
            }
        }
    }

    private fun checked(type: String?): String? = KotlinReflectionPolicy.CHECKED_REFERENCES[type] ?: type
}
