package com.lagradost.runtime.dex

import com.googlecode.d2j.DexLabel
import com.googlecode.d2j.Method
import com.googlecode.d2j.dex.writer.DexFileWriter
import com.googlecode.d2j.node.DexCodeNode
import com.googlecode.d2j.reader.Op
import com.googlecode.d2j.visitors.DexCodeVisitor
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.Opcodes
import java.io.File
import java.net.URLClassLoader
import java.nio.file.Path
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** [LinearRemoveLocal] must leave every method as dex2jar's own step does. */
class LinearRemoveLocalTest {

    @Test
    fun `made-up methods come out the same`() {
        val said = compare(SameAsDex2jar.MADE_UP)

        val (left, removed) = Regex("""same: \d+, (\d+) with phis left, (\d+) with phis removed""").find(said)?.destructured ?: error(said)
        // Else they were too simple to prove anything.
        assertTrue(left.toInt() > SameAsDex2jar.METHODS / 2 && removed.toInt() > SameAsDex2jar.METHODS / 2, said)
    }

    /** `CS_TEST_DEX_FOLDER`: a folder of plugins (`.cs3`), every method of which is compared. */
    @Test
    fun `methods of real plugins come out the same`() {
        val plugins = System.getenv("CS_TEST_DEX_FOLDER") ?: return
        val said = compare(plugins)
        assertTrue("same: " in said, said)
    }

    /**
     * Where two locals mean the same, dex2jar keeps the one its hash sets happen to name first, so
     * from run to run its own output differs. In a JVM that gives every object the same hash, it does not.
     */
    private fun compare(what: String): String {
        val java = File(System.getProperty("java.home"), "bin/java").path
        val hashes = listOf("-XX:+UnlockExperimentalVMOptions", "-XX:hashCode=2")
        val command = listOf(java) + hashes + listOf("-cp", System.getProperty("java.class.path"), SameAsDex2jar::class.java.name, what)
        val process = ProcessBuilder(command).redirectErrorStream(true).start()
        return process.inputStream.bufferedReader().readText()
    }

    /** A value from before two loops, one inside the other, that neither changes: each loop's phi for it refers to the other's. */
    @Test
    fun `phis that only know each other are the value they started with`() {
        val loopInALoop = DexCodeNode().apply {
            val (outer, inner, done) = List(3) { DexLabel() }
            visitRegister(2)
            visitConstStmt(Op.CONST, 0, 7)
            visitConstStmt(Op.CONST, 1, 8)
            visitLabel(outer)
            visitJumpStmt(Op.IF_LTZ, 0, -1, done)
            visitLabel(inner)
            visitStmt3R(Op.ADD_INT, 0, 0, 1)
            visitJumpStmt(Op.IF_LTZ, 0, -1, inner)
            visitJumpStmt(Op.GOTO, -1, -1, outer)
            visitLabel(done)
            visitStmt1R(Op.RETURN, 1)
        }

        val outcome = Outcome(loopInALoop, LinearRemoveLocal())

        assertEquals(4, outcome.phisBefore, "one for each register and loop")
        assertEquals(2, outcome.phisAfter, outcome.text)
    }

    /** The whole conversion, with the step where the build's patch puts it (`patch_extension_loader.py`). */
    @Test
    fun `a converted method still computes the same`(@TempDir folder: Path) {
        val jar = File(folder.toFile(), "made.jar")
        val result = DexConverter.convert(dexOf(::sumOfQuotients), jar)
        assertTrue(result.isClean, "${result.failedMethods} ${result.errors}")

        val answer = URLClassLoader(arrayOf(jar.toURI().toURL()), javaClass.classLoader).use { loader ->
            loader.loadClass("org.example.Made").getMethod("up", Int::class.java).invoke(null, 5)
        }

        // 100/5 + 100/4 + 100/3 + 100/2 + 100/1, 1000 for the division by zero, and 6 times 0.5.
        assertEquals(20 + 25 + 33 + 50 + 100 + 1000 + 3, answer)
    }

    private fun dexOf(body: (DexCodeVisitor) -> Unit): ByteArray {
        val file = DexFileWriter()
        val type = file.visit(Opcodes.ACC_PUBLIC, "Lorg/example/Made;", "Ljava/lang/Object;", null)
        val method = type.visitMethod(Opcodes.ACC_PUBLIC or Opcodes.ACC_STATIC, Method("Lorg/example/Made;", "up", arrayOf("I"), "I"))
        method.visitCode().also { body(it) }.visitEnd()
        method.visitEnd()
        type.visitEnd()
        file.visitEnd()
        return file.toByteArray()
    }

    /** `long sum; double halves; for (n = argument; n >= 0; n--) { sum += 100 / n, or 1000; halves += 0.5 }`. */
    private fun sumOfQuotients(code: DexCodeVisitor) = with(code) {
        val (again, done, start, end, handler) = List(5) { DexLabel() }
        val next = DexLabel()
        visitRegister(12)
        visitTryCatch(start, end, arrayOf(handler), arrayOf("Ljava/lang/ArithmeticException;"))
        visitConstStmt(Op.CONST_WIDE, 0, 0L)
        visitConstStmt(Op.CONST_WIDE, 2, 0L)
        visitConstStmt(Op.CONST, 4, 100)
        visitLabel(again)
        visitJumpStmt(Op.IF_LTZ, 11, -1, done)
        visitLabel(start)
        visitStmt3R(Op.DIV_INT, 5, 4, 11)
        visitLabel(end)
        visitLabel(next)
        visitStmt2R(Op.INT_TO_LONG, 6, 5)
        visitStmt3R(Op.ADD_LONG, 0, 0, 6)
        visitConstStmt(Op.CONST_WIDE, 8, java.lang.Double.doubleToLongBits(0.5))
        visitStmt3R(Op.ADD_DOUBLE, 2, 2, 8)
        visitStmt2R1N(Op.ADD_INT_LIT8, 11, 11, -1)
        visitJumpStmt(Op.GOTO, -1, -1, again)
        visitLabel(handler)
        visitStmt1R(Op.MOVE_EXCEPTION, 10)
        visitConstStmt(Op.CONST, 5, 1000)
        visitJumpStmt(Op.GOTO, -1, -1, next)
        visitLabel(done)
        visitStmt2R(Op.LONG_TO_INT, 5, 0)
        visitStmt2R(Op.DOUBLE_TO_INT, 10, 2)
        visitStmt3R(Op.ADD_INT, 5, 5, 10)
        visitStmt1R(Op.RETURN, 5)
    }
}
