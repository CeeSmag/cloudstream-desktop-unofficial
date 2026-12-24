package android.content.res

/** Reads one file of the plugin's archive by its full name (`res/layout/settings.xml`). */
fun interface DesktopResourceFiles {
    fun read(name: String): ByteArray?
}

/**
 * A plugin's `resources.arsc`: which resources it has and their values, as Android's build tools wrote
 * them. Immutable once read, so any thread may use it.
 *
 * Where a resource has several variants (language, dark theme, screen density) the one Android would
 * take on an English phone in dark mode is kept.
 */
class DesktopResourceTable private constructor(
    private val files: DesktopResourceFiles,
    private val names: Map<String, Int>,
    private val entries: Map<Int, Entry>,
) {
    internal class Entry(
        val packageName: String,
        val type: String,
        val name: String,
        val value: ResourceValue?,
        val bag: List<Pair<Int, ResourceValue>>,
        val parent: Int,
        val variant: ResourceVariant,
    )

    /** The id of `type/name`, or 0 when there is none, as Android answers. The package is not checked. */
    fun identifier(name: String, type: String?): Int {
        val short = name.substringAfter(':')
        val key = if ('/' in short) short else "${type.orEmpty()}/$short"
        return names[key] ?: 0
    }

    fun has(id: Int): Boolean = id in entries
    fun entryName(id: Int): String? = entries[id]?.name
    fun typeName(id: Int): String? = entries[id]?.type
    fun packageName(id: Int): String? = entries[id]?.packageName

    /** The value behind [id], references followed; null when there is none or they never end. */
    fun value(id: Int): ResourceValue? {
        var current = id
        repeat(MAX_REFERENCES) {
            val value = entries[current]?.value ?: return null
            if (!value.isReference || value.data == 0) return value
            if (value.data !in entries) return value
            current = value.data
        }
        return null
    }

    /** The values of an array, in order. */
    fun array(id: Int): List<ResourceValue>? = entries[id]?.takeIf { it.value == null }?.bag?.map { it.second }

    /** What a `<style>` sets, by attribute name; what the style sets itself wins over its parents. */
    fun style(id: Int): Map<String, ResourceValue> {
        val result = LinkedHashMap<String, ResourceValue>()
        var current = id
        repeat(MAX_REFERENCES) {
            val entry = entries[current] ?: return result
            for ((attribute, value) in entry.bag) {
                attributeName(attribute)?.let { result.putIfAbsent(it, value) }
            }
            current = entry.parent
        }
        return result
    }

    fun attributeName(id: Int): String? = FrameworkResources.attributeName(id) ?: entries[id]?.name

    /** The density a picture was made for, in pixels per dp. */
    fun densityOf(id: Int): Float = entries[id]?.variant?.density?.takeIf { it in 1..MAX_DENSITY }?.let { it / 160f } ?: 1f

    fun file(name: String): ByteArray? = files.read(name)

    companion object {
        private const val MAX_REFERENCES = 20
        private const val MAX_DENSITY = 1000
        private const val TABLE = 0x0002
        private const val PACKAGE = 0x0200
        private const val TYPE = 0x0201
        private const val SPARSE = 0x01
        private const val SHORT_OFFSETS = 0x02
        private const val COMPLEX = 0x0001
        private const val COMPACT = 0x0008
        private const val NAME = "resources.arsc"

        /** The archive's table, or null when it has none or one that cannot be read. */
        fun read(files: DesktopResourceFiles): DesktopResourceTable? {
            val bytes = files.read(NAME) ?: return null
            return try {
                Reader(ResourceBytes(bytes)).table(files)
            } catch (broken: RuntimeException) {
                System.err.println("[plugin-resources] unreadable $NAME: ${broken.javaClass.simpleName}: ${broken.message}")
                null
            }
        }
    }

    private class Reader(private val bytes: ResourceBytes) {
        private var strings: List<String> = emptyList()
        private val entries = HashMap<Int, Entry>()

        fun table(files: DesktopResourceFiles): DesktopResourceTable {
            val table = bytes.chunk(0, bytes.size)
            require(table.type == TABLE) { "not a resource table" }
            bytes.chunks(table.body, table.end) { chunk ->
                when (chunk.type) {
                    ResourceBytes.STRING_POOL -> strings = bytes.strings(chunk)
                    PACKAGE -> readPackage(chunk)
                }
            }
            val names = HashMap<String, Int>()
            for ((id, entry) in entries) names["${entry.type}/${entry.name}"] = id
            return DesktopResourceTable(files, names, entries)
        }

        private fun readPackage(chunk: ResourceBytes.Chunk) {
            val packageId = bytes.i32(chunk.at + 8)
            val name = StringBuilder()
            for (i in 0 until 128) {
                val unit = bytes.u16(chunk.at + 12 + 2 * i)
                if (unit == 0) break
                name.append(unit.toChar())
            }
            val typeNamesAt = chunk.at + bytes.i32(chunk.at + 268)
            val keyNamesAt = chunk.at + bytes.i32(chunk.at + 276)
            val types = bytes.strings(bytes.chunk(typeNamesAt, chunk.end))
            val keys = bytes.strings(bytes.chunk(keyNamesAt, chunk.end))
            bytes.chunks(chunk.body, chunk.end) { part ->
                if (part.type == TYPE) readType(part, Package(packageId, name.toString(), types, keys))
            }
        }

        private class Package(val id: Int, val name: String, val types: List<String>, val keys: List<String>)

        private fun readType(chunk: ResourceBytes.Chunk, owner: Package) {
            val typeId = bytes.u8(chunk.at + 8)
            val flags = bytes.u8(chunk.at + 9)
            val count = bytes.count(chunk.at + 12)
            val entriesAt = chunk.at + bytes.count(chunk.at + 16)
            val variant = ResourceVariant.read(bytes, chunk.at + 20)
            val type = owner.types.getOrNull(typeId - 1) ?: return
            if (!variant.usable) return
            for (i in 0 until count) {
                val index: Int
                val offset: Int
                if (flags and SPARSE != 0) {
                    index = bytes.u16(chunk.body + 4 * i)
                    offset = bytes.u16(chunk.body + 4 * i + 2) * 4
                } else if (flags and SHORT_OFFSETS != 0) {
                    index = i
                    val short = bytes.u16(chunk.body + 2 * i)
                    offset = if (short == 0xFFFF) -1 else short * 4
                } else {
                    index = i
                    offset = bytes.i32(chunk.body + 4 * i)
                }
                if (offset < 0) continue
                val id = (owner.id shl 24) or (typeId shl 16) or index
                val known = entries[id]
                if (known == null || variant.isBetterThan(known.variant)) {
                    entries[id] = readEntry(entriesAt + offset, owner, type, variant)
                }
            }
        }

        private fun readEntry(at: Int, owner: Package, type: String, variant: ResourceVariant): Entry {
            val flags = bytes.u16(at + 2)
            if (flags and COMPACT != 0) {
                val dataType = flags shr 8
                val data = bytes.i32(at + 4)
                val text = if (dataType == ResourceValue.STRING) strings.getOrNull(data) else null
                val key = owner.keys.getOrElse(bytes.u16(at)) { "" }
                return Entry(owner.name, type, key, ResourceValue(dataType, data, text), emptyList(), 0, variant)
            }
            val key = owner.keys.getOrElse(bytes.i32(at + 4)) { "" }
            if (flags and COMPLEX == 0) {
                val value = bytes.value(at + bytes.u16(at), strings)
                return Entry(owner.name, type, key, value, emptyList(), 0, variant)
            }
            val parent = bytes.i32(at + 8)
            val count = bytes.count(at + 12)
            val from = at + bytes.u16(at)
            val bag = List(count) { i ->
                bytes.i32(from + 12 * i) to bytes.value(from + 12 * i + 4, strings)
            }
            return Entry(owner.name, type, key, null, bag, parent, variant)
        }
    }
}
