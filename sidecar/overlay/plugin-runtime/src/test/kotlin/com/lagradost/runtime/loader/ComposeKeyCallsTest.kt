package com.lagradost.runtime.loader

import org.junit.jupiter.api.Test
import org.objectweb.asm.Opcodes
import org.objectweb.asm.tree.MethodInsnNode
import org.objectweb.asm.tree.MethodNode
import org.objectweb.asm.tree.TypeInsnNode
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ComposeKeyCallsTest {
    private val event = "androidx/compose/ui/input/key/KeyEvent"
    private val bridge = "androidx/compose/ui/input/key/AndroidKeyEvents"
    private val method = MethodNode(Opcodes.ACC_STATIC, "onKey", "()V", null, null)

    private fun rewrite(owner: String, name: String, descriptor: String) =
        ComposeKeyCalls.tryRewrite(method, owner, name, descriptor)

    private fun emitted() = method.instructions.map {
        when (it) {
            is MethodInsnNode -> "${it.owner}.${it.name}${it.desc}"
            is TypeInsnNode -> "cast ${it.desc}"
            else -> it.toString()
        }
    }

    @Test
    fun `the android event inside a compose key event comes from the bridge`() {
        assertTrue(rewrite(event, "unbox-impl", "()Landroid/view/KeyEvent;"))
        assertEquals(listOf("$bridge.unbox(Ljava/lang/Object;)Landroid/view/KeyEvent;"), emitted())
    }

    @Test
    fun `a compose key event made from an android one keeps its type`() {
        assertTrue(rewrite(event, "box-impl", "(Landroid/view/KeyEvent;)L$event;"))
        assertEquals(listOf("$bridge.box(Landroid/view/KeyEvent;)Ljava/lang/Object;", "cast $event"), emitted())
    }

    @Test
    fun `other calls stay as they are`() {
        assertFalse(rewrite(event, "unbox-impl", "()Ljava/lang/Object;"))
        assertFalse(rewrite(event, "toString", "()Ljava/lang/String;"))
        assertFalse(rewrite("com/example/KeyEvent", "unbox-impl", "()Landroid/view/KeyEvent;"))
        assertEquals(emptyList(), emitted())
    }
}
