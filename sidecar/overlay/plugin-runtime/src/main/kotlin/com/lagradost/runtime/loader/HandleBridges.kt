package com.lagradost.runtime.loader

import com.lagradost.runtime.security.GuardedMemberPolicy
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.ConstantDynamic
import org.objectweb.asm.Handle
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.Type
import org.objectweb.asm.tree.ClassNode
import org.objectweb.asm.tree.MethodInsnNode

/**
 * Points method handles (`Executors::newCachedThreadPool`, `builder::build`) at what a call would do.
 *
 * The rewriter only sees calls. So for a handle to a member whose call it replaces, the class gets a
 * small static method with that very call in it, which goes through the rewriter like any other, and
 * the handle points there. What is replaced is found out by asking [rewriter], not from a list: a new
 * replacement holds for handles without another line. Must come before the rewriter in the chain.
 */
internal class HandleBridges(next: ClassVisitor, private val rewriter: (ClassVisitor) -> ClassVisitor) : ClassVisitor(Opcodes.ASM9, next) {

    private var className = ""
    private var isInterface = false
    private val names = HashSet<String>()
    private val bridges = LinkedHashMap<Handle, String>()

    override fun visit(version: Int, access: Int, name: String, signature: String?, superName: String?, interfaces: Array<out String>?) {
        className = name
        isInterface = access and Opcodes.ACC_INTERFACE != 0
        super.visit(version, access, name, signature, superName, interfaces)
    }

    override fun visitMethod(access: Int, name: String, descriptor: String?, signature: String?, exceptions: Array<out String>?): MethodVisitor? {
        names += name
        val next = super.visitMethod(access, name, descriptor, signature, exceptions) ?: return null
        return object : MethodVisitor(Opcodes.ASM9, next) {
            override fun visitLdcInsn(value: Any?) = super.visitLdcInsn(bridged(value))

            override fun visitInvokeDynamicInsn(name: String?, descriptor: String?, bootstrap: Handle, vararg arguments: Any?) =
                super.visitInvokeDynamicInsn(name, descriptor, bridged(bootstrap) as Handle, *arguments.map(::bridged).toTypedArray())
        }
    }

    override fun visitEnd() {
        for ((handle, name) in bridges) writeBridge(handle, name)
        super.visitEnd()
    }

    private fun bridged(constant: Any?): Any? = when (constant) {
        is Handle -> if (isReplacedCall(constant, rewriter)) bridgeTo(constant) else constant
        is ConstantDynamic -> ConstantDynamic(
            constant.name,
            constant.descriptor,
            bridged(constant.bootstrapMethod) as Handle,
            *Array(constant.bootstrapMethodArgumentCount) { bridged(constant.getBootstrapMethodArgument(it)) },
        )
        else -> constant
    }

    private fun bridgeTo(handle: Handle): Handle {
        val name = bridges.getOrPut(handle) {
            generateSequence(bridges.size) { it + 1 }.map { "guarded\$$it" }.first { it !in names }.also { names += it }
        }
        return Handle(Opcodes.H_INVOKESTATIC, className, name, bridgeDescriptor(handle, className), isInterface)
    }

    private fun writeBridge(handle: Handle, name: String) {
        val visibility = if (isInterface) Opcodes.ACC_PUBLIC else Opcodes.ACC_PRIVATE
        val descriptor = bridgeDescriptor(handle, className)
        val body = super.visitMethod(visibility or Opcodes.ACC_STATIC or Opcodes.ACC_SYNTHETIC, name, descriptor, null, null) ?: return
        body.visitCode()
        if (handle.tag == Opcodes.H_NEWINVOKESPECIAL) {
            body.visitTypeInsn(Opcodes.NEW, handle.owner)
            body.visitInsn(Opcodes.DUP)
        }
        var slot = 0
        for (type in Type.getArgumentTypes(descriptor)) {
            body.visitVarInsn(type.getOpcode(Opcodes.ILOAD), slot)
            slot += type.size
        }
        body.visitMethodInsn(OPCODES.getValue(handle.tag), handle.owner, handle.name, handle.desc, handle.isInterface)
        body.visitInsn(Type.getReturnType(descriptor).getOpcode(Opcodes.IRETURN))
        body.visitMaxs(0, 0)
        body.visitEnd()
    }

    companion object {
        /** The instruction that does what a handle of this kind does; handles to fields have none. */
        private val OPCODES = mapOf(
            Opcodes.H_INVOKEVIRTUAL to Opcodes.INVOKEVIRTUAL,
            Opcodes.H_INVOKESTATIC to Opcodes.INVOKESTATIC,
            Opcodes.H_INVOKESPECIAL to Opcodes.INVOKESPECIAL,
            Opcodes.H_NEWINVOKESPECIAL to Opcodes.INVOKESPECIAL,
            Opcodes.H_INVOKEINTERFACE to Opcodes.INVOKEINTERFACE,
        )

        /**
         * Whether plugin code may hold [handle] as it stands: not when a call of the member would be
         * replaced, and not when the member is denied.
         */
        fun mayStay(handle: Handle, targets: CallTargets): Boolean {
            val ref = targets.of(MemberRef(handle.owner, handle.name, handle.desc))
            if (targets.handlesClosedType(ref)) return false
            if (GuardedMemberPolicy.isGuardedOwner(ref.owner)) return GuardedMemberPolicy.ruleFor(ref) == MemberRule.Allow
            return !isReplacedCall(handle) { PluginCallRewriter(it, targets) }
        }

        /** Lets [rewriter] have the call and looks whether the same one, and nothing else, comes out. */
        private fun isReplacedCall(handle: Handle, rewriter: (ClassVisitor) -> ClassVisitor): Boolean {
            val opcode = OPCODES[handle.tag] ?: return false
            val written = ClassNode()
            val visitor = rewriter(written)
            visitor.visit(Opcodes.V1_8, Opcodes.ACC_PUBLIC, "Probe", null, "java/lang/Object", null)
            val method = visitor.visitMethod(Opcodes.ACC_STATIC, "probe", bridgeDescriptor(handle, handle.owner), null, null)
            method.visitMethodInsn(opcode, handle.owner, handle.name, handle.desc, handle.isInterface)
            val call = written.methods.single().instructions.singleOrNull() as? MethodInsnNode ?: return true
            return call.opcode != opcode || call.owner != handle.owner || call.name != handle.name || call.desc != handle.desc
        }

        /** The receiver comes first; `super::name` has the class itself as its receiver. */
        private fun bridgeDescriptor(handle: Handle, self: String): String = when (handle.tag) {
            Opcodes.H_INVOKESTATIC -> handle.desc
            Opcodes.H_NEWINVOKESPECIAL -> handle.desc.substringBeforeLast(')') + ")L${handle.owner};"
            Opcodes.H_INVOKESPECIAL -> handle.desc.replaceFirst("(", "(L$self;")
            else -> handle.desc.replaceFirst("(", "(${Type.getObjectType(handle.owner).descriptor}")
        }
    }
}
