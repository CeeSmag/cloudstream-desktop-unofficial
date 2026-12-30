package com.lagradost.runtime.loader

import com.lagradost.runtime.security.CallRewrites
import com.lagradost.runtime.security.GuardedMemberPolicy
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes

/**
 * Rewrites plugin call sites of [GuardedMemberPolicy] and [CallRewrites] `Redirect` members to their
 * static stand-in, e.g. `invokestatic InetAddress.getByName` -> `invokestatic InetAddressStub.getByName` and
 * `invokevirtual Inet4Address.getHostName()` -> `invokestatic InetAddressStub.getHostName(InetAddress)`, or
 * `invokeinterface KClass.getMembers()` -> `invokestatic KotlinReflectionStub.getMembers(KDeclarationContainer)`.
 *
 * Part of [PluginCallRewriter], which runs on the JAR and on every class as it loads, so a JAR from an
 * older cache is still guarded. A rewritten site names the stub, so running both passes is harmless.
 *
 * Stateless.
 */
object GuardedCallRewriter {

    private const val SUPER_CALLS = "com/lagradost/runtime/loader/stubs/SuperCallStub"

    /**
     * Emits the guarded call into [mv] and returns `true` when the call is a replaced member;
     * returns `false` (emitting nothing) for anything else.
     */
    fun tryRewrite(mv: MethodVisitor, opcode: Int, ref: MemberRef): Boolean {
        val rule = redirectFor(ref) ?: return false
        if (opcode == Opcodes.INVOKESPECIAL && rule.instance) checkSuperCall(mv, ref)
        // A site whose opcode does not match the member kind is left alone; the verifier refuses it.
        val expected = when {
            rule.onInterface -> Opcodes.INVOKEINTERFACE
            rule.instance -> Opcodes.INVOKEVIRTUAL
            else -> Opcodes.INVOKESTATIC
        }
        if (opcode != expected) return false
        mv.visitMethodInsn(Opcodes.INVOKESTATIC, rule.owner, rule.name, rule.descriptor, false)
        return true
    }

    /** `super.name()` of a plugin's subclass: the call stays, behind a check that trusted plugins pass. */
    private fun checkSuperCall(mv: MethodVisitor, ref: MemberRef) {
        mv.visitLdcInsn("${ref.owner.substringAfterLast('/')}.${ref.name}")
        mv.visitMethodInsn(Opcodes.INVOKESTATIC, SUPER_CALLS, "check", "(Ljava/lang/String;)V", false)
    }

    private fun redirectFor(ref: MemberRef): MemberRule.Redirect? =
        if (GuardedMemberPolicy.isGuardedOwner(ref.owner)) GuardedMemberPolicy.ruleFor(ref) as? MemberRule.Redirect else CallRewrites.redirectFor(ref)
}
