package com.lagradost.runtime.loader

import com.lagradost.runtime.security.FileRules
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.commons.LocalVariablesSorter

/**
 * Every replacement of a call in plugin code, in one place: used on the JAR
 * ([PluginBytecodeTransformer]) and on each class as it loads ([CompatPluginClassLoader]), where
 * running it a second time changes nothing. [HandleBridges] asks it what it does to a call to find out
 * what a method handle may point at, so do not replace calls anywhere else.
 */
internal class PluginCallRewriter(next: ClassVisitor, private val targets: CallTargets) : ClassVisitor(Opcodes.ASM9, next) {

    private var superName: String? = null

    override fun visit(version: Int, access: Int, name: String?, signature: String?, superName: String?, interfaces: Array<out String>?) {
        this.superName = superName
        super.visit(version, access, name, signature, superName, interfaces)
    }

    override fun visitMethod(access: Int, name: String?, descriptor: String?, signature: String?, exceptions: Array<out String>?): MethodVisitor? {
        val next = super.visitMethod(access, name, descriptor, signature, exceptions) ?: return null
        val fresh = FreshChecks()
        return fresh.andThen(Calls(access, descriptor.orEmpty(), fresh, next))
    }

    /** Its superclass makes room for locals of its own next to the plugin's. */
    private inner class Calls(access: Int, descriptor: String, private val fresh: FreshChecks, next: MethodVisitor) :
        LocalVariablesSorter(Opcodes.ASM9, access, descriptor, next) {
        override fun visitMethodInsn(opcode: Int, owner: String, name: String, descriptor: String, isInterface: Boolean) {
            if (ComposeKeyCalls.tryRewrite(mv, owner, name, descriptor)) return
            if (GuardedCallRewriter.tryRewrite(mv, opcode, targets.of(MemberRef(owner, name, descriptor)))) return
            val ref = MemberRef(owner, name, descriptor)
            if (!fresh.holdPath() && FileCallRewriter.tryRewrite(mv, opcode, ref)) return
            val checks = FileRules.checksFor(ref)
            if (checks.isNotEmpty() && !fresh.hold(checks.dropWhile { it == null }) && !owner.startsWith(STUBS) && !targets.isOwnMember(ref)) {
                FileCallRewriter.checkArguments(mv, ref, checks, ::newLocal)
            }
            super.visitMethodInsn(opcode, owner, name, descriptor, isInterface)
            if (owner == REQUESTS && name == "<init>" && superName != REQUESTS) attachBaseClient()
        }

        /** A plugin's own `Requests` starts with the app's client (cookies, Cloudflare checks). */
        private fun attachBaseClient() {
            super.visitInsn(Opcodes.DUP)
            super.visitMethodInsn(Opcodes.INVOKESTATIC, STUBS + "RequestsStub", "attachGlobalBaseClient", "(L$REQUESTS;)V", false)
        }
    }

    private companion object {
        const val STUBS = "com/lagradost/runtime/loader/stubs/"
        const val REQUESTS = "com/lagradost/nicehttp/Requests"
    }
}
