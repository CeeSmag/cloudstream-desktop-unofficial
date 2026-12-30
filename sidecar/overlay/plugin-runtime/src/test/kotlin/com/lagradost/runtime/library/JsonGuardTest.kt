package com.lagradost.runtime.library

import com.lagradost.runtime.testsupport.GuardedWorld
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File
import kotlin.test.assertContains
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Jackson builds, fills, reads and finds for a plugin what the plugin may itself, and no more. */
class JsonGuardTest {

    @TempDir
    lateinit var tempDir: File

    @Test
    fun `Jackson does nothing for a plugin that is closed to it`() {
        assertTrue(world.plugins("names", tempDir, REFUSED, "RefusedJson").size >= 25)

        assertEquals(emptyList(), world.plugins("waysLeftOpen", tempDir, REFUSED, "RefusedJson"))
        assertEquals(emptyList(), world.plugins("waysLeftOpenUntransformed", tempDir, REFUSED, "RefusedJson"))
    }

    @Test
    fun `each of these ways works for a trusted plugin`() =
        assertEquals(emptyList(), world.plugins("closedToTrusted", tempDir, REFUSED, "RefusedJson"))

    @Test
    fun `ordinary JSON is read and written`() {
        assertTrue(world.plugins("names", tempDir, ORDINARY, "OrdinaryJson").size >= 18)

        assertEquals(emptyList(), world.plugins("failures", tempDir, ORDINARY, "OrdinaryJson"))
        assertEquals(emptyList(), world.plugins("failuresWhenTrusted", tempDir, ORDINARY, "OrdinaryJson"))
    }

    @Test
    fun `neither do Gson, org-json and other helpers`() {
        assertTrue(world.plugins("names", tempDir, REFUSED_GSON, "RefusedGson").size >= 15)

        assertEquals(emptyList(), world.plugins("waysLeftOpen", tempDir, REFUSED_GSON, "RefusedGson"))
        assertEquals(emptyList(), world.plugins("waysLeftOpenUntransformed", tempDir, REFUSED_GSON, "RefusedGson"))
        assertEquals(emptyList(), world.plugins("closedToTrusted", tempDir, REFUSED_GSON, "RefusedGson"))
    }

    @Test
    fun `ordinary Gson and org-json work`() {
        assertTrue(world.plugins("names", tempDir, ORDINARY_GSON, "OrdinaryGson").size >= 14)

        assertEquals(emptyList(), world.plugins("failures", tempDir, ORDINARY_GSON, "OrdinaryGson"))
        assertEquals(emptyList(), world.plugins("failuresWhenTrusted", tempDir, ORDINARY_GSON, "OrdinaryGson"))
    }

    @Test
    fun `trusted and untrusted plugins read at the same time`() =
        assertEquals(emptyList(), world.plugins("askedTogether", tempDir, REFUSED, "RefusedJson", "byTypeInProperty").take(3))

    /** Data may name the plugin's own classes; what the plugin may not name, its data may not either. */
    @Test
    fun `classes are found by name when the plugin may have them`() {
        for (name in listOf("org.madeup.Named", "[Lorg.madeup.Named;", "java.util.ArrayList", "kotlin.Pair")) {
            assertEquals(listOf(name), world.plugins("foundByName", tempDir, name))
        }
        for (name in listOf("java.lang.Thread", "[Ljava.lang.Thread;", "[[Ljava.lang.Thread;", "com.lagradost.runtime.loader.ExtensionLoader", "sun.misc.Unsafe")) {
            assertContains(world.plugins("foundByName", tempDir, name).single(), "closed to plugins", message = name)
        }
    }

    private companion object {
        const val REFUSED = "com.example.json.refused"
        const val ORDINARY = "com.example.json.ordinary"
        const val REFUSED_GSON = "com.example.gson.refused"
        const val ORDINARY_GSON = "com.example.gson.ordinary"
        val world get() = GuardedWorld.shared
    }
}
