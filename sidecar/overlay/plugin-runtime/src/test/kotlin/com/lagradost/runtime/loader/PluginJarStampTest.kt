package com.lagradost.runtime.loader

import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File
import java.io.IOException
import java.nio.file.Path
import java.security.MessageDigest
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class PluginJarStampTest {

    @Test
    fun `digestOf is the lowercase hex SHA-256 of the file`(@TempDir dir: Path) {
        val source = File(dir.toFile(), "ExamplePlugin.cs3").apply { writeBytes(ByteArray(200_000) { (it % 251).toByte() }) }
        val expected = MessageDigest.getInstance("SHA-256").digest(source.readBytes())
            .joinToString("") { "%02x".format(it) }
        assertEquals(expected, PluginJarStamp.digestOf(source))
    }

    @Test
    fun `matches only the recorded digest of an existing jar`(@TempDir dir: Path) {
        val jar = File(dir.toFile(), "ExamplePlugin-jvm.jar")
        assertFalse(PluginJarStamp.matches(jar, DIGEST_A), "no jar")
        jar.writeText("jar")
        assertFalse(PluginJarStamp.matches(jar, DIGEST_A), "no stamp")
        PluginJarStamp.record(jar, DIGEST_A)
        assertTrue(PluginJarStamp.matches(jar, DIGEST_A))
        assertFalse(PluginJarStamp.matches(jar, DIGEST_B))
        PluginJarStamp.stampFileOf(jar).writeText("not a digest")
        assertFalse(PluginJarStamp.matches(jar, DIGEST_A), "a malformed stamp is missing")
    }

    @Test
    fun `forget removes the stamp and tolerates none`(@TempDir dir: Path) {
        val jar = File(dir.toFile(), "ExamplePlugin-jvm.jar").apply { writeText("jar") }
        PluginJarStamp.forget(jar)
        PluginJarStamp.record(jar, DIGEST_A)
        PluginJarStamp.forget(jar)
        assertFalse(PluginJarStamp.stampFileOf(jar).exists())
    }

    @Test
    fun `a rewrite interrupted before its stamp leaves nothing reusable`(@TempDir dir: Path) {
        val jar = File(dir.toFile(), "ExamplePlugin-jvm.jar").apply { writeText("converted from A") }
        PluginJarStamp.record(jar, DIGEST_A)

        // Converting B begins: the stamp goes first, then the jar is overwritten, then the process dies.
        PluginJarStamp.forget(jar)
        jar.writeText("half of B")

        assertFalse(PluginJarStamp.matches(jar, DIGEST_A), "restoring A must not reuse B's bytes")
        assertFalse(PluginJarStamp.matches(jar, DIGEST_B), "B's jar was never finished")
    }

    @Test
    fun `failure markers apply to their own digest, empty ones to every version`(@TempDir dir: Path) {
        val marker = File(dir.toFile(), "ExamplePlugin.d2j_failed")
        assertFalse(PluginJarStamp.failureApplies(marker, DIGEST_A), "no marker")
        marker.createNewFile()
        assertTrue(PluginJarStamp.failureApplies(marker, DIGEST_A), "upstream's empty marker")
        assertTrue(PluginJarStamp.failureApplies(marker, DIGEST_B), "upstream's empty marker")
        PluginJarStamp.recordFailure(marker, DIGEST_B)
        assertTrue(PluginJarStamp.failureApplies(marker, DIGEST_B))
        assertFalse(PluginJarStamp.failureApplies(marker, DIGEST_A), "B failing says nothing about A")
    }

    @Test
    fun `failure keys are per version and forgetFailures clears every version of one plugin`() {
        val failures = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()
        failures += PluginJarStamp.failureKey("ExamplePlugin", DIGEST_A)
        failures += PluginJarStamp.failureKey("ExamplePlugin", DIGEST_B)
        failures += "ExamplePlugin"
        failures += PluginJarStamp.failureKey("ExamplePluginTwo", DIGEST_A)
        assertFalse(PluginJarStamp.failureKey("ExamplePlugin", DIGEST_A) == PluginJarStamp.failureKey("ExamplePlugin", DIGEST_B))

        PluginJarStamp.forgetFailures(failures, "ExamplePlugin")

        assertEquals(setOf(PluginJarStamp.failureKey("ExamplePluginTwo", DIGEST_A)), failures.toSet())
    }

    @Test
    fun `concurrent stamp writes are never seen torn and leave no temporary files`(@TempDir dir: Path) {
        val jar = File(dir.toFile(), "ExamplePlugin-jvm.jar").apply { writeText("jar") }
        PluginJarStamp.record(jar, DIGEST_A)
        val pool = Executors.newFixedThreadPool(WRITERS + READERS)
        val start = CountDownLatch(1)
        val problem = AtomicReference<String?>(null)
        repeat(WRITERS) { writer ->
            pool.execute {
                start.await()
                repeat(ROUNDS) { round ->
                    PluginJarStamp.record(jar, if ((writer + round) % 2 == 0) DIGEST_A else DIGEST_B)
                }
            }
        }
        repeat(READERS) {
            pool.execute {
                start.await()
                repeat(ROUNDS) {
                    val seen = stampText(jar)
                    if (seen != null && seen != DIGEST_A && seen != DIGEST_B) problem.compareAndSet(null, seen)
                }
            }
        }
        start.countDown()
        pool.shutdown()
        assertTrue(pool.awaitTermination(JOIN_TIMEOUT_SECONDS, TimeUnit.SECONDS), "writers and readers finished")

        assertEquals(null, problem.get(), "a reader saw a torn stamp")
        assertTrue(PluginJarStamp.matches(jar, DIGEST_A) || PluginJarStamp.matches(jar, DIGEST_B))
        assertEquals(emptyList(), dir.toFile().listFiles()!!.filter { it.name.endsWith(".tmp") }.map { it.name })
    }

    /** The stamp text, or null while a replace briefly hides it (Windows). */
    private fun stampText(jar: File): String? =
        try {
            PluginJarStamp.stampFileOf(jar).takeIf { it.exists() }?.readText()?.trim()
        } catch (_: IOException) {
            null
        }

    private companion object {
        val DIGEST_A = "a".repeat(64)
        val DIGEST_B = "b".repeat(64)
        const val WRITERS = 4
        const val READERS = 4
        const val ROUNDS = 500
        const val JOIN_TIMEOUT_SECONDS = 20L
    }
}
