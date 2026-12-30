package com.lagradost.runtime.library

import com.lagradost.runtime.security.PluginSecurityPolicy
import com.lagradost.runtime.testsupport.GuardedWorld
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** What helpers of the libraries would find, call or define for a plugin is what it could itself. */
class HelperGuardTest {

    @TempDir
    lateinit var tempDir: File

    private val world = GuardedWorld.shared

    @Test
    fun `no helper reaches what is closed to the plugin`() {
        assertTrue(world.plugins("names", tempDir, REFUSED, "RefusedHelpers").size >= 20)

        assertEquals(emptyList(), world.plugins("waysLeftOpen", tempDir, REFUSED, "RefusedHelpers"))
        assertEquals(emptyList(), world.plugins("waysLeftOpenUntransformed", tempDir, REFUSED, "RefusedHelpers"))
        assertEquals(emptyList(), world.plugins("waysLeftOpen", tempDir, "com.example.helpers.opener", "RefusedOpener"))
    }

    /** Then it is the guard that refuses, and not something wrong with the way. */
    @Test
    fun `these ways work for a trusted plugin`() {
        val closed = world.plugins("closedToTrusted", tempDir, REFUSED, "RefusedHelpers").map { it.substringBefore(':') }

        assertEquals(WITHOUT_AN_ANSWER, closed.toSet())
    }

    @Test
    fun `ordinary uses go on, and nothing is noted`() {
        assertTrue(world.plugins("names", tempDir, ORDINARY, "OrdinaryHelpers").size >= 10)

        assertEquals(emptyList(), world.plugins("failures", tempDir, ORDINARY, "OrdinaryHelpers"))
        assertEquals(emptyList(), world.plugins("failuresWhenTrusted", tempDir, ORDINARY, "OrdinaryHelpers"))
    }

    @Test
    fun `file systems and the finder of services have no open names`() {
        for (name in listOf("okio.FileSystem", "okio.ForwardingFileSystem", "okio.ZipFileSystem", "kotlinx.coroutines.internal.FastServiceLoader")) {
            assertFalse(PluginSecurityPolicy.isClassAllowed(name), name)
        }
        for (name in listOf("okio.Path", "okio.Okio", "okio.Buffer", "kotlinx.coroutines.internal.MainDispatcherLoader")) {
            assertTrue(PluginSecurityPolicy.isClassAllowed(name), name)
        }
    }

    private companion object {
        const val REFUSED = "com.example.helpers.refused"
        const val ORDINARY = "com.example.helpers.ordinary"

        /** They get as far as the library, which then finds four bytes that are no class, or no exception and no adapter. */
        val WITHOUT_AN_ANSWER = setOf("classOfOwnBytes", "constructorOfCoroutines", "constructorOfLifecycle", "functionOfOwnBytes")
    }
}
