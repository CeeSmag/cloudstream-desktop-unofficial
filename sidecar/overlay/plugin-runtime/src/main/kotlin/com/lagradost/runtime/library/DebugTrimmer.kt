package com.lagradost.runtime.library

import org.objectweb.asm.AnnotationVisitor
import org.objectweb.asm.Attribute
import org.objectweb.asm.ClassReader
import org.objectweb.asm.ClassVisitor
import org.objectweb.asm.ClassWriter
import org.objectweb.asm.Label
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import org.objectweb.asm.TypePath

/**
 * Takes out of a class what only debuggers read: names of local variables, where inlined code came from,
 * and Kotlin's notes on suspended functions. A JVM keeps all of it in memory. The numbers of the lines
 * stay, for the log. Stateless.
 */
internal object DebugTrimmer {
    private const val COROUTINE_NOTES = "Lkotlin/coroutines/jvm/internal/DebugMetadata;"

    fun trim(bytes: ByteArray): ByteArray {
        val writer = ClassWriter(0)
        val trimmer = Trimmer(writer)
        ClassReader(bytes).accept(trimmer, 0)
        // What an unknown attribute refers to is lost in a class written anew.
        return if (trimmer.hasUnknown) bytes else writer.toByteArray()
    }

    private class Trimmer(next: ClassVisitor) : ClassVisitor(Opcodes.ASM9, next) {
        var hasUnknown = false

        override fun visitSource(source: String?, debug: String?) = super.visitSource(source, null)

        override fun visitAttribute(attribute: Attribute) {
            hasUnknown = true
        }

        override fun visitAnnotation(descriptor: String, visible: Boolean): AnnotationVisitor? =
            if (descriptor == COROUTINE_NOTES) null else super.visitAnnotation(descriptor, visible)

        override fun visitMethod(access: Int, name: String, descriptor: String, signature: String?, exceptions: Array<String>?): MethodVisitor {
            val next = super.visitMethod(access, name, descriptor, signature, exceptions)
            return object : MethodVisitor(Opcodes.ASM9, next) {
                override fun visitAttribute(attribute: Attribute) {
                    hasUnknown = true
                }

                override fun visitLocalVariable(name: String, descriptor: String, signature: String?, start: Label, end: Label, index: Int) = Unit

                override fun visitLocalVariableAnnotation(
                    type: Int, path: TypePath?, start: Array<Label>, end: Array<Label>, index: IntArray, descriptor: String, visible: Boolean,
                ): AnnotationVisitor? = null
            }
        }
    }
}
