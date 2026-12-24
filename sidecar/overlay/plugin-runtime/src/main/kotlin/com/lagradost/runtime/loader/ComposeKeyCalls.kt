package com.lagradost.runtime.loader

import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes

/**
 * On Android a Compose key event holds an `android.view.KeyEvent`; on the desktop it holds something
 * else, so the two calls that go between them do not exist here. They are led to a bridge of the sidecar
 * that translates the event. Without it, a plugin that listens to keys fails on the first key typed.
 *
 * Stateless.
 */
object ComposeKeyCalls {
    private const val EVENT = "androidx/compose/ui/input/key/KeyEvent"
    private const val ANDROID_EVENT = "Landroid/view/KeyEvent;"
    private const val BRIDGE = "androidx/compose/ui/input/key/AndroidKeyEvents"

    /** Emits the call to the bridge and returns `true` when this is one of the two; else emits nothing. */
    fun tryRewrite(mv: MethodVisitor, owner: String, name: String, descriptor: String): Boolean {
        if (owner != EVENT) return false
        when {
            name == "unbox-impl" && descriptor == "()$ANDROID_EVENT" ->
                mv.visitMethodInsn(Opcodes.INVOKESTATIC, BRIDGE, "unbox", "(Ljava/lang/Object;)$ANDROID_EVENT", false)
            name == "box-impl" && descriptor == "($ANDROID_EVENT)L$EVENT;" -> {
                mv.visitMethodInsn(Opcodes.INVOKESTATIC, BRIDGE, "box", "($ANDROID_EVENT)Ljava/lang/Object;", false)
                mv.visitTypeInsn(Opcodes.CHECKCAST, EVENT)
            }
            else -> return false
        }
        return true
    }
}
