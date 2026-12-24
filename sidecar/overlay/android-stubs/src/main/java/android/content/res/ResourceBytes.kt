package android.content.res

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Bounds-checked reads of Android's binary resource files (`resources.arsc`, compiled XML). The bytes
 * come from an untrusted plugin: a read outside the file throws, and the callers treat that as "no
 * resources" instead of trusting a size field.
 */
internal class ResourceBytes(bytes: ByteArray) {
    private val buffer: ByteBuffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
    val size: Int = bytes.size

    fun u8(at: Int): Int = buffer.get(at).toInt() and 0xFF
    fun u16(at: Int): Int = buffer.getShort(at).toInt() and 0xFFFF
    fun i32(at: Int): Int = buffer.getInt(at)

    /** A size or a count: refuses what cannot fit in the file, so nothing loops or allocates by it. */
    fun count(at: Int): Int {
        val value = i32(at)
        require(value in 0..size) { "bad size $value at $at" }
        return value
    }

    fun value(at: Int, strings: List<String>): ResourceValue {
        val type = u8(at + 3)
        val data = i32(at + 4)
        return ResourceValue(type, data, if (type == ResourceValue.STRING) strings.getOrNull(data) else null)
    }

    /** One chunk of the file: [type], its header and the whole of it, checked to lie inside [end]. */
    class Chunk(val at: Int, val type: Int, val headerSize: Int, val size: Int) {
        val end: Int get() = at + size
        val body: Int get() = at + headerSize
    }

    fun chunk(at: Int, end: Int): Chunk {
        val chunk = Chunk(at, u16(at), u16(at + 2), i32(at + 4))
        require(chunk.headerSize >= 8 && chunk.size >= chunk.headerSize && chunk.size <= end - at) { "bad chunk at $at" }
        return chunk
    }

    inline fun chunks(from: Int, end: Int, action: (Chunk) -> Unit) {
        var at = from
        while (at + 8 <= end) {
            val chunk = chunk(at, end)
            action(chunk)
            at = chunk.end
        }
    }

    fun strings(chunk: Chunk): List<String> {
        val count = count(chunk.at + 8)
        val utf8 = i32(chunk.at + 16) and UTF8_FLAG != 0
        val start = chunk.at + count(chunk.at + 20)
        return List(count) { index ->
            val at = start + i32(chunk.body + 4 * index)
            if (utf8) utf8Text(at) else utf16Text(at)
        }
    }

    private fun utf8Text(from: Int): String {
        // First the length in UTF-16 units (not needed), then in bytes; each takes one or two bytes.
        val at = from + if (u8(from) and 0x80 != 0) 2 else 1
        val first = u8(at)
        val long = first and 0x80 != 0
        val length = if (long) ((first and 0x7F) shl 8) or u8(at + 1) else first
        return text(at + if (long) 2 else 1, length, Charsets.UTF_8)
    }

    private fun utf16Text(from: Int): String {
        val first = u16(from)
        val long = first and 0x8000 != 0
        val length = if (long) ((first and 0x7FFF) shl 16) or u16(from + 2) else first
        return text(from + if (long) 4 else 2, Math.multiplyExact(length, 2), Charsets.UTF_16LE)
    }

    private fun text(at: Int, length: Int, charset: java.nio.charset.Charset): String {
        require(length in 0..size - at) { "bad text length $length at $at" }
        val bytes = ByteArray(length)
        buffer.get(at, bytes)
        return String(bytes, charset)
    }

    companion object {
        const val STRING_POOL = 0x0001
        private const val UTF8_FLAG = 0x100
    }
}
