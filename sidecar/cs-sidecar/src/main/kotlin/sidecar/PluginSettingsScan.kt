package sidecar

import org.objectweb.asm.ClassReader
import org.objectweb.asm.Opcodes
import org.objectweb.asm.tree.AbstractInsnNode
import org.objectweb.asm.tree.ClassNode
import org.objectweb.asm.tree.InsnNode
import org.objectweb.asm.tree.IntInsnNode
import org.objectweb.asm.tree.LdcInsnNode
import org.objectweb.asm.tree.MethodInsnNode
import org.objectweb.asm.tree.MethodNode
import org.objectweb.asm.tree.VarInsnNode
import org.objectweb.asm.tree.analysis.Analyzer
import org.objectweb.asm.tree.analysis.Frame
import org.objectweb.asm.tree.analysis.SourceInterpreter
import org.objectweb.asm.tree.analysis.SourceValue

/** Where a preference read gets its `SharedPreferences` from, as far as the code shows. */
sealed interface PrefSource {
    /** `context.getSharedPreferences(name, mode)` with a constant name. */
    data class Named(val name: String) : PrefSource

    /** The app's own preferences (`DataStore.getSharedPrefs`, `PreferenceManager.getDefaultSharedPreferences`). */
    data object AppPrefs : PrefSource
}

/** One preference read with a constant key; [source] is null when the code does not show it. */
data class ScannedKey(val source: PrefSource?, val key: String, val kind: String, val default: Any?)

/** What a plugin's bytecode says about its preferences. */
data class PrefScan(val files: Set<String>, val usesAppPrefs: Boolean, val keys: List<ScannedKey>)

/**
 * Lists the preferences a plugin's code reads, before it has run: every `SharedPreferences.getX(key,
 * default)` whose key is a constant (directly or through a local variable set from one) and every
 * constant file name given to `Context.getSharedPreferences`. It only lists: nothing is written, so a
 * wrong guess cannot change what the plugin reads (the pinned client's scan wrote its guessed defaults).
 */
object PluginSettingsScan {
    private const val PREFS = "android/content/SharedPreferences"
    private const val MAX_CHASE = 4

    /** `SharedPreferences` getter -> the kind the app shows. */
    private val GETTERS = mapOf(
        "getString" to "text",
        "getBoolean" to "bool",
        "getInt" to "int",
        "getLong" to "long",
        "getFloat" to "float",
        "getStringSet" to "text_set",
    )

    fun scan(classes: Sequence<ByteArray>): PrefScan {
        val files = linkedSetOf<String>()
        var usesAppPrefs = false
        val keys = linkedSetOf<ScannedKey>()
        // Methods by top-level class: Kotlin puts lambdas and companions in nested classes
        // (`DonationManager$show$1`), which belong with the class that opened the file.
        val byFamily = linkedMapOf<String, MutableList<PrefScan>>()
        for (bytes in classes) {
            val node = readClass(bytes) ?: continue
            val found = node.methods.mapNotNull { scanMethod(node.name, it) }
            if (found.isNotEmpty()) byFamily.getOrPut(node.name.substringBefore('$')) { mutableListOf() } += found
        }
        for (found in byFamily.values) {
            val familySources = found.flatMap { it.files.map(PrefSource::Named) } +
                listOfNotNull(PrefSource.AppPrefs.takeIf { found.any { it.usesAppPrefs } })
            // A key read where the code does not show its file belongs to the file its own class
            // opens, when that is one (a library class keeps its own file to itself).
            val familySource = familySources.distinct().singleOrNull()
            for (method in found) {
                files += method.files
                usesAppPrefs = usesAppPrefs || method.usesAppPrefs
                keys += method.keys.map { if (it.source == null) it.copy(source = familySource) else it }
            }
        }
        return PrefScan(files, usesAppPrefs, keys.toList())
    }

    private fun readClass(bytes: ByteArray): ClassNode? = try {
        ClassNode().also { ClassReader(bytes).accept(it, ClassReader.SKIP_DEBUG or ClassReader.SKIP_FRAMES) }
    } catch (_: Throwable) {
        null
    }

    private fun scanMethod(owner: String, method: MethodNode): PrefScan? {
        val insns = method.instructions ?: return null
        if (insns.size() == 0 || insns.none(::isPrefCall)) return null
        val frames = try {
            Analyzer(SourceInterpreter()).analyze(owner, method)
        } catch (_: Throwable) {
            return null
        }
        val reader = MethodReader(method, frames)
        val sources = insns.mapNotNull { insn -> (insn as? MethodInsnNode)?.let { reader.sourceOf(it) } }
        val keys = insns.mapNotNull { it as? MethodInsnNode }
            .filter { it.owner == PREFS && it.name in GETTERS }
            .flatMap { reader.keysOf(it, GETTERS.getValue(it.name), sources.toSet()) }
        return PrefScan(
            files = sources.filterIsInstance<PrefSource.Named>().map { it.name }.toSet(),
            usesAppPrefs = PrefSource.AppPrefs in sources,
            keys = keys,
        )
    }

    private fun isPrefCall(insn: AbstractInsnNode): Boolean {
        val call = insn as? MethodInsnNode ?: return false
        return call.owner == PREFS || prefSourceKind(call) != null
    }

    /** "named" for `getSharedPreferences(String, int)`, "app" for the app-preference helpers. */
    private fun prefSourceKind(call: MethodInsnNode): String? = when {
        call.name == "getSharedPreferences" && call.desc.startsWith("(Ljava/lang/String;I)") -> "named"
        call.owner == "com/lagradost/cloudstream3/utils/DataStore" &&
            (call.name == "getSharedPrefs" || call.name == "getDefaultSharedPrefs") -> "app"
        call.owner == "androidx/preference/PreferenceManager" && call.name == "getDefaultSharedPreferences" -> "app"
        else -> null
    }

    /** Reads constants and preference sources off one analysed method. */
    private class MethodReader(private val method: MethodNode, private val frames: Array<Frame<SourceValue>?>) {
        private fun frameAt(insn: AbstractInsnNode): Frame<SourceValue>? =
            frames.getOrNull(method.instructions.indexOf(insn))

        /** The preference source a call opens, or null when it opens none. */
        fun sourceOf(call: MethodInsnNode): PrefSource? = when (prefSourceKind(call)) {
            "app" -> PrefSource.AppPrefs
            "named" -> {
                val frame = frameAt(call)
                val name = frame?.let { constantsOf(it.getStack(it.stackSize - 2), 0) }?.singleOrNull() as? String
                name?.let { PrefSource.Named(it) }
            }
            else -> null
        }

        /** Every constant key a getter is called with, attributed to its `SharedPreferences`. */
        fun keysOf(call: MethodInsnNode, kind: String, methodSources: Set<PrefSource>): List<ScannedKey> {
            val frame = frameAt(call) ?: return emptyList()
            if (frame.stackSize < 3) return emptyList()
            val receiver = frame.getStack(frame.stackSize - 3)
            val key = frame.getStack(frame.stackSize - 2)
            val default = frame.getStack(frame.stackSize - 1)
            val source = receiverSource(receiver, 0) ?: methodSources.singleOrNull()
            val defaultValue = constantsOf(default, 0)?.singleOrNull()?.let { asKind(it, kind) }
            return constantsOf(key, 0).orEmpty().filterIsInstance<String>()
                .map { ScannedKey(source, it, kind, defaultValue) }
        }

        private fun receiverSource(value: SourceValue, depth: Int): PrefSource? {
            val insn = value.insns.singleOrNull() ?: return null
            return when (insn) {
                is MethodInsnNode -> sourceOf(insn)
                is VarInsnNode -> chaseLocal(insn, depth) { receiverSource(it, depth + 1) }?.singleOrNull()
                else -> null
            }
        }

        /**
         * The constants a value may be (its sources that are not constants are left out: a key
         * that is `"addonhub_addon"` or `"addonhub_addon" + i` lists `"addonhub_addon"`); null when none is.
         */
        fun constantsOf(value: SourceValue, depth: Int): List<Any?>? {
            val found = mutableListOf<Any?>()
            for (insn in value.insns) {
                if (insn is VarInsnNode) {
                    chaseLocal(insn, depth) { constantsOf(it, depth + 1) }?.forEach { found.addAll(it) }
                    continue
                }
                val constant = constantOf(insn)
                if (constant != null) found += constant.value
            }
            return found.distinct().takeIf { it.isNotEmpty() }
        }

        private data class Constant(val value: Any?)

        private fun constantOf(insn: AbstractInsnNode): Constant? = when (insn) {
            is LdcInsnNode -> (insn.cst as? String ?: insn.cst as? Number)?.let { Constant(it) }
            is IntInsnNode -> if (insn.opcode == Opcodes.BIPUSH || insn.opcode == Opcodes.SIPUSH) Constant(insn.operand) else null
            is InsnNode -> smallConstant(insn.opcode)
            else -> null
        }

        private fun smallConstant(opcode: Int): Constant? = when (opcode) {
            Opcodes.ACONST_NULL -> Constant(null)
            in Opcodes.ICONST_M1..Opcodes.ICONST_5 -> Constant(opcode - Opcodes.ICONST_0)
            Opcodes.LCONST_0, Opcodes.LCONST_1 -> Constant((opcode - Opcodes.LCONST_0).toLong())
            Opcodes.FCONST_0, Opcodes.FCONST_1, Opcodes.FCONST_2 -> Constant((opcode - Opcodes.FCONST_0).toFloat())
            else -> null
        }

        /** Follows a local variable load to the values stored into it. */
        private fun <T> chaseLocal(load: VarInsnNode, depth: Int, read: (SourceValue) -> T?): List<T>? {
            if (depth >= MAX_CHASE || load.opcode !in Opcodes.ILOAD..Opcodes.ALOAD) return null
            val frame = frameAt(load) ?: return null
            if (load.`var` >= frame.locals) return null
            val results = mutableListOf<T>()
            for (store in frame.getLocal(load.`var`).insns) {
                if (store !is VarInsnNode || store.opcode !in Opcodes.ISTORE..Opcodes.ASTORE) continue
                val before = frameAt(store) ?: continue
                if (before.stackSize == 0) continue
                read(before.getStack(before.stackSize - 1))?.let { results += it }
            }
            return results.takeIf { it.isNotEmpty() }
        }

        /** A default as the kind reads it: booleans are compiled as 0 and 1. */
        private fun asKind(value: Any?, kind: String): Any? = when {
            kind == "bool" && value is Int -> value != 0
            kind == "float" && value is Number -> value.toFloat()
            kind == "long" && value is Number -> value.toLong()
            else -> value
        }
    }
}
