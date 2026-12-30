package com.lagradost.runtime.loader.stubs

import com.lagradost.common.logging.LogBuffer
import com.lagradost.runtime.loader.PluginTrust
import com.lagradost.runtime.security.CallRewrites
import com.lagradost.runtime.testsupport.GuardedWorld
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.Type
import java.io.File
import java.security.Security
import java.util.Locale
import java.util.TimeZone
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import java.util.logging.Logger
import kotlin.concurrent.thread
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertSame
import kotlin.test.assertTrue

/** What a plugin changes for the whole process is left out, without an error; the app's HTTPS runs on it. */
class ProcessSettingsStubTest {

    @TempDir
    lateinit var tempDir: File

    private val world = GuardedWorld.shared

    @Test
    fun `an untrusted plugin changes nothing for the others, and runs`() {
        val before = settings()

        assertTrue(world.plugins("names", tempDir, PROCESS, "ProcessSettings").size >= 10)
        assertEquals(emptyList(), world.plugins("failures", tempDir, PROCESS, "ProcessSettings"))
        assertEquals(before, settings())
    }

    /** That each of the functions does change something when it may is also what makes the test above one. */
    @Test
    fun `trusted plugins keep the real calls`() {
        val before = settings()
        val changed = world.plugins("failuresWhenTrusted", tempDir, PROCESS, "ProcessSettings").map { it.substringBefore(':') }

        assertEquals(world.plugins("names", tempDir, PROCESS, "ProcessSettings"), changed)
        assertEquals(before, settings(), "not put back")
    }

    /** A plugin has no way to make a handler, but it could take away the one that is there. */
    @Test
    fun `whoever hears of failed threads goes on hearing of them`() {
        PluginTrust.noteUntrustedPlugin()
        val before = Thread.getDefaultUncaughtExceptionHandler()
        val listener = Thread.UncaughtExceptionHandler { _, _ -> }
        Thread.setDefaultUncaughtExceptionHandler(listener)
        try {
            ThreadStub.setDefaultUncaughtExceptionHandler(null)
            assertSame(listener, Thread.getDefaultUncaughtExceptionHandler())
        } finally {
            Thread.setDefaultUncaughtExceptionHandler(before)
        }
    }

    @Test
    fun `loggers of a plugin's own name are its own`() {
        assertEquals(4, world.plugins("names", tempDir, OWN, "OwnLoggers").size)
        assertEquals(emptyList(), world.plugins("failures", tempDir, OWN, "OwnLoggers"))
        assertEquals(emptyList(), world.plugins("failuresWhenTrusted", tempDir, OWN, "OwnLoggers"))
    }

    @Test
    fun `a name belongs to whoever has loggers of it, below it or above it`() {
        for (name in listOf("", "com", "com.lagradost", "org", "org.jsoup", "okhttp3", "okhttp3.OkHttpClient", "javax.net.ssl", "sidecar", "org.sqlite.core")) {
            assertFalse(LoggerNames.isFree(name), name)
        }
        for (name in listOf(null, "ExampleTube", "org.example.tube", "com.example", "okhttp", "global")) assertTrue(LoggerNames.isFree(name), "$name")
    }

    @Test
    fun `every member that changes a logger has a stand-in`() {
        val changes = Logger::class.java.declaredMethods.filter { java.lang.reflect.Modifier.isPublic(it.modifiers) }
            .filter { it.name.startsWith("set") || it.name.startsWith("add") || it.name.startsWith("remove") || it.name == "getHandlers" }
        val withoutStandIn = changes.filter { method ->
            CallRewrites.all().keys.none { it.owner == "java/util/logging/Logger" && it.name == method.name && it.descriptor == Type.getMethodDescriptor(method) }
        }
        assertTrue(changes.size >= 8)
        assertEquals(emptyList(), withoutStandIn.map { it.name })
    }

    @Test
    fun `many plugins' threads at once get the same answer, and the log one line`() {
        PluginTrust.noteUntrustedPlugin()
        val start = CountDownLatch(1)
        val wrong = AtomicInteger()
        val threads = List(8) {
            thread {
                start.await()
                repeat(500) { if (ProcessSettingsStub.addProvider(null) != -1) wrong.incrementAndGet() }
            }
        }
        start.countDown()
        threads.forEach { it.join(10_000) }

        assertTrue(threads.none { it.isAlive } && wrong.get() == 0)
        assertTrue(LogBuffer.getSnapshot().count { "Left out a change of the security providers" in it.message } <= 1)
    }

    private fun settings() = listOf(
        Security.getProviders().map { it.name }, Locale.getDefault(), Locale.getDefault(Locale.Category.FORMAT), TimeZone.getDefault().id,
        System.`in`, System.out, System.err, Logger.getLogger("").handlers.toList(), Logger.getLogger("").level,
    )

    private companion object {
        const val PROCESS = "com.example.process"
        const val OWN = "com.example.process.own"
    }
}
