package com.lagradost.runtime.library

import com.lagradost.runtime.testsupport.GuardedWorld
import com.lagradost.runtime.testsupport.SyntheticClass
import org.junit.jupiter.api.Test
import org.objectweb.asm.Opcodes
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.CyclicBarrier
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotSame
import kotlin.test.assertSame
import kotlin.test.assertTrue

class GuardedLibraryLoaderTest {

    /** Initialising a class has the JVM verify it, so this also proves that what was added fits. */
    @Test
    fun `every guarded class loads with its guards`() {
        val names = LibraryGuards.weavers().keys.filter { GuardedWorld.shared.loader.getResource(it.replace('.', '/') + ".class") != null }
        assertTrue(names.size >= LEAST_GUARDED)
        for (name in names) assertSame(GuardedWorld.shared.loader, Class.forName(name, true, GuardedWorld.shared.loader).classLoader, name)
    }

    @Test
    fun `the program is not guarded outside of the loader`() {
        assertFalse(LibraryGuards.isInstalled())
        assertFailsWith<SecurityException> { LibraryGuards.requireInstalled() }

        assertEquals(true, GuardedWorld.shared.call(LibraryGuards::class.java.name, "isInstalled"))
    }

    /** A newer library may do it another way; then nobody knows what its guards are worth. */
    @Test
    fun `a class that is not what was reviewed is refused`() {
        val plain = SyntheticClass("org/example/Library").method("call", "()V") { visitInsn(Opcodes.RETURN) }.bytes()

        val nothingToGuard = assertFailsWith<IllegalStateException> { LibraryWeaver.weave(plain, GuardedClass("Library")) }
        val noSuchMethod = assertFailsWith<IllegalStateException> {
            LibraryWeaver.weave(plain, GuardedClass("Library", EntryGuard("find(Ljava/lang/Class;)V", 0, "checkMembers"), isGuardedByCall = false))
        }

        assertTrue(nothingToGuard.message!!.contains("no longer has a call to guard"))
        assertTrue(noSuchMethod.message!!.contains("no longer has find"))
    }

    @Test
    fun `run starts a function in here and hands its failure back`() {
        val before = Thread.currentThread().contextClassLoader

        val failure = assertFailsWith<IllegalStateException> { GuardedWorld.shared.loader.run(Program::class.java.name, "start") }

        assertEquals("guarded=true, context=true", failure.message)
        assertSame(before, Thread.currentThread().contextClassLoader)
    }

    /** Several threads want the same classes first; each must get the one guarded class. */
    @Test
    fun `classes load in parallel`() = repeat(ROUNDS) {
        GuardedWorld().use { world ->
            val names = LibraryGuards.weavers().keys.toList()
            val seen = ConcurrentLinkedQueue<Pair<String, Any>>()
            val barrier = CyclicBarrier(THREADS)
            val threads = (0 until THREADS).map { number ->
                Thread {
                    barrier.await()
                    val order = if (number % 2 == 0) names else names.reversed()
                    for (name in order) seen += name to runCatching { Class.forName(name, false, world.loader) }.getOrElse { it }
                }.apply { start() }
            }
            threads.forEach { it.join() }

            for ((name, found) in seen.groupBy({ it.first }, { it.second })) {
                assertEquals(THREADS, found.size)
                val type = found.toSet().single() as Class<*>
                assertNotSame(javaClass.classLoader, type.classLoader, name)
            }
        }
    }

    object Program {
        @JvmStatic
        fun start() {
            val isContext = Thread.currentThread().contextClassLoader === javaClass.classLoader
            throw IllegalStateException("guarded=${LibraryGuards.isInstalled()}, context=$isContext")
        }
    }

    private companion object {
        const val ROUNDS = 5
        const val THREADS = 8

        /** Some of the libraries come with the sidecar only; its own tests look for all of them. */
        const val LEAST_GUARDED = 30
    }
}
