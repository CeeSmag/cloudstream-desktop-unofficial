package com.lagradost.runtime.loader

import com.lagradost.runtime.security.GuardedMemberPolicy
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.Handle
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes

/**
 * Refuses a class of an untrusted plugin in which a guarded member is left after the rewrites, called
 * or behind a method handle. The verifier says so before the plugin starts; this is the same rule for a
 * class that comes to the loader another way.
 */
internal class MemberGuardVisitor(next: ClassVisitor, private val targets: CallTargets) : ClassVisitor(Opcodes.ASM9, next) {

    override fun visitMethod(
        access: Int,
        name: String?,
        descriptor: String?,
        signature: String?,
        exceptions: Array<out String>?,
    ): MethodVisitor? {
        val next = super.visitMethod(access, name, descriptor, signature, exceptions) ?: return null
        return Guard(next)
    }

    private inner class Guard(next: MethodVisitor) : MethodVisitor(Opcodes.ASM9, next) {
        override fun visitMethodInsn(opcode: Int, owner: String, name: String, descriptor: String, isInterface: Boolean) {
            requireOpen(owner, name, descriptor)
            super.visitMethodInsn(opcode, owner, name, descriptor, isInterface)
        }

        override fun visitFieldInsn(opcode: Int, owner: String, name: String, descriptor: String) {
            requireOpen(owner, name, descriptor)
            super.visitFieldInsn(opcode, owner, name, descriptor)
        }

        override fun visitLdcInsn(value: Any?) {
            requireOpenHandles(value)
            super.visitLdcInsn(value)
        }

        override fun visitInvokeDynamicInsn(name: String?, descriptor: String?, bootstrap: Handle?, vararg arguments: Any?) {
            requireOpenHandles(bootstrap)
            arguments.forEach(::requireOpenHandles)
            super.visitInvokeDynamicInsn(name, descriptor, bootstrap, *arguments)
        }

        private fun requireOpen(owner: String, name: String, descriptor: String) {
            val ref = targets.of(MemberRef(owner, name, descriptor))
            if (targets.handlesClosedType(ref)) refuse(owner, name)
            if (!GuardedMemberPolicy.isGuardedOwner(ref.owner)) return
            if (GuardedMemberPolicy.ruleFor(ref) != MemberRule.Allow) refuse(owner, name)
        }

        private fun requireOpenHandles(constant: Any?) {
            for (handle in GuardedMemberPolicy.handlesIn(constant)) {
                if (!HandleBridges.mayStay(handle, targets)) refuse(handle.owner, handle.name)
            }
        }

        private fun refuse(owner: String, name: String): Nothing =
            throw SecurityException("Plugin Security: '${owner.replace('/', '.')}.$name' may not be used this way.")
    }
}
