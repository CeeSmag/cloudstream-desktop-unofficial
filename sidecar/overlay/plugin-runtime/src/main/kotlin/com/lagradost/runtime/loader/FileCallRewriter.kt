package com.lagradost.runtime.loader

import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes

/**
 * Sends the path a plugin makes or opens a file with through `PluginFileSecurityStub`, which keeps it
 * in the plugin's own folder. Stateless.
 */
internal object FileCallRewriter {

    private const val STUB = "com/lagradost/runtime/loader/stubs/PluginFileSecurityStub"
    private const val STRING = "Ljava/lang/String;"
    private const val FILE = "Ljava/io/File;"

    private val OPENERS = listOf("FileInputStream", "FileOutputStream", "FileReader", "FileWriter", "RandomAccessFile").map { "java/io/$it" }.toSet()

    /** Emits the call with a checked path and returns `true` when [ref] makes or opens a file. */
    fun tryRewrite(mv: MethodVisitor, opcode: Int, ref: MemberRef): Boolean {
        if (opcode != Opcodes.INVOKESPECIAL || ref.name != "<init>") return false
        return when (ref.owner) {
            "java/io/File" -> makesFile(mv, ref)
            in OPENERS -> opensFile(mv, ref)
            else -> false
        }
    }

    private fun makesFile(mv: MethodVisitor, ref: MemberRef): Boolean {
        val descriptor = when (ref.descriptor) {
            "($STRING)V" -> mv.check("checkPath", "($STRING)$STRING").let { ref.descriptor }
            "($STRING$STRING)V" -> mv.check("checkParentChild", "($STRING$STRING)$STRING").let { "($STRING)V" }
            "($FILE$STRING)V" -> mv.check("checkFileChildPath", "($FILE$STRING)$STRING").let { "($STRING)V" }
            "(Ljava/net/URI;)V" -> mv.check("checkUri", "(Ljava/net/URI;)Ljava/net/URI;").let { ref.descriptor }
            else -> return false
        }
        mv.visitMethodInsn(Opcodes.INVOKESPECIAL, ref.owner, ref.name, descriptor, false)
        return true
    }

    private fun opensFile(mv: MethodVisitor, ref: MemberRef): Boolean {
        val isPath = ref.descriptor.startsWith("($STRING")
        when (ref.descriptor) {
            "($STRING)V", "($FILE)V" -> mv.checkFirst(isPath)
            "($STRING$STRING)V", "($FILE$STRING)V", "(${STRING}Z)V", "(${FILE}Z)V" -> {
                mv.visitInsn(Opcodes.SWAP)
                mv.checkFirst(isPath)
                mv.visitInsn(Opcodes.SWAP)
            }
            else -> return false
        }
        mv.visitMethodInsn(Opcodes.INVOKESPECIAL, ref.owner, ref.name, ref.descriptor, false)
        return true
    }

    private fun MethodVisitor.checkFirst(isPath: Boolean) =
        if (isPath) check("checkPath", "($STRING)$STRING") else check("checkFile", "($FILE)$FILE")

    private fun MethodVisitor.check(name: String, descriptor: String) = visitMethodInsn(Opcodes.INVOKESTATIC, STUB, name, descriptor, false)
}
