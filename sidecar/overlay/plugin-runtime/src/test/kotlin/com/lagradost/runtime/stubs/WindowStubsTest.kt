package com.lagradost.runtime.stubs

import android.graphics.drawable.Drawable
import android.view.Window
import android.view.WindowManager
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertSame

/** Contract tests for the Window stub: the members plugins compiled against Android link to. */
class WindowStubsTest {
    private companion object {
        /** android.view.Gravity.BOTTOM (the stubs have no Gravity class). */
        const val BOTTOM = 80
    }

    @Test
    fun `setAttributes with LayoutParams has the exact Android signature`() {
        val method = Window::class.java.getMethod("setAttributes", WindowManager.LayoutParams::class.java)
        assertEquals(Void.TYPE, method.returnType, "plugins link to (LayoutParams)V")
    }

    @Test
    fun `members of the pinned stub are all still there`() {
        val window = Window::class.java
        assertNotNull(window.getMethod("setAttributes", Any::class.java))
        assertNotNull(window.getMethod("setDimAmount", Float::class.javaPrimitiveType))
        assertNotNull(window.getMethod("setBackgroundDrawable", Drawable::class.java))
    }

    @Test
    fun `getAttributes before any set returns a default layout`() {
        val attributes = Window().attributes
        assertNotNull(attributes)
    }

    @Test
    fun `setAttributes then getAttributes returns the params given`() {
        val window = Window()
        val params = WindowManager.LayoutParams().apply {
            gravity = BOTTOM
            width = 640
            height = 360
            x = 10
            y = 20
        }
        window.attributes = params
        assertSame(params, window.attributes)
        assertEquals(640, window.attributes.width)
    }

    @Test
    fun `setAttributes with null keeps the current layout`() {
        val window = Window()
        val before = window.attributes
        window.setAttributes(null as WindowManager.LayoutParams?)
        assertSame(before, window.attributes)
    }
}
