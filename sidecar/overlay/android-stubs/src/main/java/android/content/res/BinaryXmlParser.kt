package android.content.res

import org.xmlpull.v1.XmlPullParser

/**
 * A compiled XML file of a plugin (`res/layout/...`), read as Android's `XmlResourceParser`. Keeps
 * the types of the values, which [DesktopAttributes] uses to lay out views and draw shapes.
 */
internal class BinaryXmlParser private constructor(
    private val events: List<Event>,
    val table: DesktopResourceTable?,
) : XmlResourceParser {

    class Attribute(val namespace: String?, val name: String, val raw: String?, val value: ResourceValue)

    class Event(val type: Int, val name: String?, val text: String?, val attributes: List<Attribute>)

    private var at = 0

    private val current: Event get() = events[at]

    override fun next(): Int {
        if (at < events.lastIndex) at++
        return current.type
    }

    override fun getEventType(): Int = current.type
    override fun getName(): String? = current.name
    override fun getText(): String? = current.text
    override fun getAttributeCount(): Int = if (current.type == XmlPullParser.START_TAG) current.attributes.size else -1
    override fun getAttributeName(index: Int): String = attribute(index).name
    override fun getAttributeNamespace(index: Int): String = attribute(index).namespace.orEmpty()
    override fun getAttributeValue(index: Int): String? = textOf(attribute(index))
    override fun getAttributeValue(namespace: String?, name: String): String? = find(namespace, name)?.let(::textOf)

    private fun attribute(index: Int): Attribute =
        current.attributes.getOrNull(index) ?: throw IndexOutOfBoundsException("attribute $index")

    private fun textOf(attribute: Attribute): String? {
        val value = attribute.value
        return when {
            value.isReference -> "@${value.data}"
            value.isThemeAttribute -> "?${value.data}"
            else -> attribute.raw ?: value.asText()
        }
    }

    fun find(namespace: String?, name: String): Attribute? = current.attributes.firstOrNull {
        it.name == name && (namespace.isNullOrEmpty() || it.namespace == namespace)
    }

    fun find(name: String): Attribute? = current.attributes.firstOrNull { it.name == name }

    private fun resource(attribute: Attribute?, default: Int): Int =
        attribute?.value?.takeIf { it.isReference }?.data ?: default

    private fun number(attribute: Attribute?, default: Int): Int =
        attribute?.value?.takeIf { it.isInteger }?.data ?: default

    private fun flag(attribute: Attribute?, default: Boolean): Boolean =
        attribute?.value?.takeIf { it.isInteger }?.let { it.data != 0 } ?: default

    override fun getAttributeResourceValue(namespace: String?, name: String, defaultValue: Int): Int =
        resource(find(namespace, name), defaultValue)

    override fun getAttributeResourceValue(index: Int, defaultValue: Int): Int = resource(attribute(index), defaultValue)

    override fun getAttributeBooleanValue(namespace: String?, name: String, defaultValue: Boolean): Boolean =
        flag(find(namespace, name), defaultValue)

    override fun getAttributeBooleanValue(index: Int, defaultValue: Boolean): Boolean = flag(attribute(index), defaultValue)

    override fun getAttributeIntValue(namespace: String?, name: String, defaultValue: Int): Int =
        number(find(namespace, name), defaultValue)

    override fun getAttributeIntValue(index: Int, defaultValue: Int): Int = number(attribute(index), defaultValue)
    override fun close() {}

    /** The current element's attributes, unchanged when this parser moves on. */
    fun snapshot(): BinaryXmlParser = BinaryXmlParser(listOf(current), table)

    companion object {
        private const val XML = 0x0003
        private const val RESOURCE_MAP = 0x0180
        private const val START_ELEMENT = 0x0102
        private const val END_ELEMENT = 0x0103
        private const val TEXT = 0x0104

        /** The parser of a compiled file, or null when these bytes are not one. */
        fun of(bytes: ByteArray, table: DesktopResourceTable?): BinaryXmlParser? = try {
            BinaryXmlParser(events(ResourceBytes(bytes)), table)
        } catch (broken: RuntimeException) {
            System.err.println("[plugin-resources] unreadable XML: ${broken.javaClass.simpleName}: ${broken.message}")
            null
        }

        private fun events(bytes: ResourceBytes): List<Event> {
            val file = bytes.chunk(0, bytes.size)
            require(file.type == XML) { "not compiled XML" }
            var strings: List<String> = emptyList()
            var ids: List<Int> = emptyList()
            val events = ArrayList<Event>()
            events += Event(XmlPullParser.START_DOCUMENT, null, null, emptyList())
            bytes.chunks(file.body, file.end) { chunk ->
                when (chunk.type) {
                    ResourceBytes.STRING_POOL -> strings = bytes.strings(chunk)
                    RESOURCE_MAP -> ids = List((chunk.size - chunk.headerSize) / 4) { bytes.i32(chunk.body + 4 * it) }
                    START_ELEMENT -> events += startElement(bytes, chunk, strings, ids)
                    END_ELEMENT ->
                        events += Event(XmlPullParser.END_TAG, strings.getOrNull(bytes.i32(chunk.body + 4)), null, emptyList())
                    TEXT ->
                        events += Event(XmlPullParser.TEXT, null, strings.getOrNull(bytes.i32(chunk.body)), emptyList())
                }
            }
            events += Event(XmlPullParser.END_DOCUMENT, null, null, emptyList())
            return events
        }

        private fun startElement(
            bytes: ResourceBytes,
            chunk: ResourceBytes.Chunk,
            strings: List<String>,
            ids: List<Int>,
        ): Event {
            val from = chunk.body + bytes.u16(chunk.body + 8)
            val size = bytes.u16(chunk.body + 10).coerceAtLeast(20)
            val attributes = List(bytes.u16(chunk.body + 12)) { i ->
                val at = from + size * i
                val nameIndex = bytes.i32(at + 4)
                // Shrunken plugins blank the names; the number then says which attribute it is.
                val name = strings.getOrNull(nameIndex)?.takeIf { it.isNotEmpty() }
                    ?: ids.getOrNull(nameIndex)?.let(FrameworkResources::attributeName).orEmpty()
                Attribute(
                    namespace = strings.getOrNull(bytes.i32(at)),
                    name = name,
                    raw = strings.getOrNull(bytes.i32(at + 8)),
                    value = bytes.value(at + 12, strings),
                )
            }
            return Event(XmlPullParser.START_TAG, strings.getOrNull(bytes.i32(chunk.body + 4)), null, attributes)
        }
    }
}
