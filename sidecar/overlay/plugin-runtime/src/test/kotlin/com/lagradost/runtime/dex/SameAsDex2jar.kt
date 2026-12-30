package com.lagradost.runtime.dex

import com.googlecode.d2j.DexLabel
import com.googlecode.d2j.Method
import com.googlecode.d2j.converter.Dex2IRConverter
import com.googlecode.d2j.node.DexCodeNode
import com.googlecode.d2j.node.DexFileNode
import com.googlecode.d2j.node.DexMethodNode
import com.googlecode.d2j.reader.DexFileReader
import com.googlecode.d2j.reader.MultiDexFileReader
import com.googlecode.d2j.reader.Op
import com.googlecode.dex2jar.ir.IrMethod
import com.googlecode.dex2jar.ir.stmt.LabelStmt
import com.googlecode.dex2jar.ir.ts.CleanLabel
import com.googlecode.dex2jar.ir.ts.DeadCodeTransformer
import com.googlecode.dex2jar.ir.ts.RemoveLocalFromSSA
import com.googlecode.dex2jar.ir.ts.StatedTransformer
import org.objectweb.asm.Opcodes
import java.io.File
import kotlin.random.Random

/** A program for [LinearRemoveLocalTest]: takes both steps through the same methods and compares every one. */
internal object SameAsDex2jar {

    const val METHODS = 2_000
    const val MADE_UP = "made-up"

    @JvmStatic
    fun main(arguments: Array<String>) {
        val what = arguments.single()
        val outcomes = if (what == MADE_UP) madeUpOutcomes() else outcomesOfPlugins(File(what))
        var (compared, withPhisLeft, withPhisRemoved) = listOf(0, 0, 0)
        for ((expected, ours) in outcomes) {
            if (ours.text != expected.text) return println("method $compared differs, dex2jar:\n${expected.text}\nours:\n${ours.text}")
            compared++
            if (expected.phisAfter > 0) withPhisLeft++
            if (expected.phisAfter < expected.phisBefore) withPhisRemoved++
        }
        println("same: $compared, $withPhisLeft with phis left, $withPhisRemoved with phis removed")
    }

    /** Each is made anew from the same number for both steps. */
    private fun madeUpOutcomes() = (0 until METHODS).asSequence().map { seed ->
        Outcome(MadeUpMethod(seed).code(), RemoveLocalFromSSA()) to Outcome(MadeUpMethod(seed).code(), LinearRemoveLocal())
    }

    private fun outcomesOfPlugins(folder: File) = folder.listFiles { file -> file.extension == "cs3" }.orEmpty().asSequence().flatMap { plugin ->
        val file = DexFileNode()
        MultiDexFileReader.open(plugin.readBytes()).accept(file, DexFileReader.SKIP_DEBUG or DexFileReader.DONT_SANITIZE_NAMES)
        file.clzs.asSequence().flatMap { it.methods.orEmpty() }.filter { it.codeNode != null }
            .map { Outcome(it.codeNode, RemoveLocalFromSSA(), it) to Outcome(it.codeNode, LinearRemoveLocal(), it) }
    }
}

/** A method after [step], as text in which the sources of a phi, a set, stand in order. */
internal class Outcome(code: DexCodeNode, step: StatedTransformer, from: DexMethodNode? = null) {
    val phisBefore: Int
    val phisAfter: Int
    val text: String

    init {
        val isStatic = from == null || from.access and Opcodes.ACC_STATIC != 0
        val method = Dex2IRConverter().convert(isStatic, from?.method ?: Method("Lorg/example/Made;", "up", emptyArray(), "I"), code)
        CleanLabel().transform(method)
        DeadCodeTransformer().transform(method)
        phisBefore = phisOf(method)
        val isChanged = step.transformReportChanged(method)
        phisAfter = phisOf(method)
        method.stmts.filterIsInstance<LabelStmt>().forEachIndexed { number, label -> label.displayName = "L$number" }
        val inOrder = PHI.replace(method.toString()) { "\u03c6(" + it.groupValues[1].split(", ").sorted().joinToString() + ")" }
        text = "changed: $isChanged\nlocals: ${method.locals}\n$inOrder"
    }

    private fun phisOf(method: IrMethod) = method.phiLabels.orEmpty().sumOf { it.phis.orEmpty().size }

    private companion object {
        val PHI = Regex("""\u03c6\(([^)]*)\)""")
    }
}

/**
 * Blocks of random statements, each ending in a jump to any other, some with an exception handler.
 * The first registers hold an int each, the pairs after them a long or a double.
 */
private class MadeUpMethod(seed: Int) {
    private val random = Random(seed)
    private val blocks = List(3 + random.nextInt(MOST_BLOCKS)) { DexLabel() }
    private val ends = blocks.map { DexLabel() }
    private val handlers = blocks.map { if (random.nextInt(3) == 0) DexLabel() else null }

    fun code() = DexCodeNode().apply {
        visitRegister(REGISTERS + 1)
        for ((number, handler) in handlers.withIndex()) {
            if (handler != null) visitTryCatch(blocks[number], ends[number], arrayOf(handler), arrayOf(null))
        }
        for (register in 0 until INTS) visitConstStmt(Op.CONST, register, register)
        for (register in INTS until REGISTERS step 2) visitConstStmt(Op.CONST_WIDE, register, register.toLong())
        for ((number, block) in blocks.withIndex()) {
            visitLabel(block)
            repeat(1 + random.nextInt(4)) { statement(this) }
            visitLabel(ends[number])
            when (random.nextInt(3)) {
                0 -> visitJumpStmt(Op.GOTO, -1, -1, blocks.random(random))
                1 -> visitJumpStmt(Op.IF_LTZ, int(), -1, blocks.random(random))
            }
        }
        visitStmt1R(Op.RETURN, int())
        for (handler in handlers.filterNotNull()) {
            visitLabel(handler)
            visitStmt1R(Op.MOVE_EXCEPTION, REGISTERS)
            visitJumpStmt(Op.GOTO, -1, -1, blocks.random(random))
        }
    }

    private fun statement(code: DexCodeNode) = with(code) {
        when (random.nextInt(8)) {
            0, 1, 2 -> visitStmt2R(Op.MOVE, int(), int())
            3, 4 -> visitStmt2R(Op.MOVE_WIDE, wide(), wide())
            5 -> visitStmt3R(Op.DIV_INT, int(), int(), int())
            6 -> visitStmt3R(Op.ADD_LONG, wide(), wide(), wide())
            else -> visitConstStmt(Op.CONST, int(), random.nextInt())
        }
    }

    private fun int() = random.nextInt(INTS)
    private fun wide() = INTS + 2 * random.nextInt((REGISTERS - INTS) / 2)

    private companion object {
        const val MOST_BLOCKS = 12
        const val INTS = 6
        const val REGISTERS = 12
    }
}
