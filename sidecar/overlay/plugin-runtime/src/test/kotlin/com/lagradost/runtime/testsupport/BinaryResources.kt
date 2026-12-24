package com.lagradost.runtime.testsupport

import java.io.ByteArrayOutputStream

/** Little-endian bytes, as Android's build tools write their files. */
class Bytes {
    private val out = ByteArrayOutputStream()
    val size: Int get() = out.size()

    fun u8(value: Int) = apply { out.write(value) }
    fun u16(value: Int) = u8(value).u8(value shr 8)
    fun i32(value: Int) = u16(value).u16(value shr 16)
    fun add(bytes: ByteArray) = apply { out.write(bytes) }
    fun zeros(count: Int) = add(ByteArray(count))
    fun toByteArray(): ByteArray = out.toByteArray()
}

private fun chunk(type: Int, header: Bytes, body: ByteArray): ByteArray =
    Bytes().u16(type).u16(8 + header.size).i32(8 + header.size + body.size).add(header.toByteArray()).add(body).toByteArray()

private fun stringPool(texts: List<String>): ByteArray {
    val offsets = Bytes()
    val data = Bytes()
    for (text in texts) {
        offsets.i32(data.size)
        val utf8 = text.toByteArray()
        data.u8(text.length).u8(utf8.size).add(utf8).u8(0)
    }
    data.zeros((4 - data.size % 4) % 4)
    val header = Bytes().i32(texts.size).i32(0).i32(UTF8).i32(28 + offsets.size).i32(0)
    return chunk(0x0001, header, offsets.toByteArray() + data.toByteArray())
}

private const val UTF8 = 0x100

/** A value of a resource or attribute: its kind and 32 bits; a text is given as itself. */
data class Value(val type: Int, val data: Int, val text: String? = null) {
    companion object {
        fun text(value: String) = Value(0x03, 0, value)
        fun color(argb: Long) = Value(0x1C, argb.toInt())
        fun dp(value: Int) = Value(0x05, (value shl 8) or 1)
        fun number(value: Int) = Value(0x10, value)
        fun reference(id: Int) = Value(0x01, id)
    }
}

/** Which phones a value is for: language, dark theme, Android version. */
data class Variant(val language: String = "", val night: Int = 0, val sdk: Int = 0)

/** Writes a plugin's `resources.arsc` with one value per name and variant. */
class ResourceTable(private val packageName: String = "com.example.plugin") {
    private class Item(val type: String, val name: String, val variant: Variant, val value: Value)

    private val items = ArrayList<Item>()

    fun add(type: String, name: String, value: Value, variant: Variant = Variant()) =
        apply { items += Item(type, name, variant, value) }

    private val types get() = items.map { it.type }.distinct()
    private fun names(type: String) = items.filter { it.type == type }.map { it.name }.distinct()

    fun id(type: String, name: String): Int =
        (0x7F shl 24) or ((types.indexOf(type) + 1) shl 16) or names(type).indexOf(name)

    fun bytes(): ByteArray {
        val texts = items.mapNotNull { it.value.text }.distinct()
        val keys = items.map { it.name }.distinct()
        val typePool = stringPool(types)
        val keyPool = stringPool(keys)
        val header = Bytes().i32(0x7F)
        repeat(128) { header.u16(packageName.getOrNull(it)?.code ?: 0) }
        header.i32(PACKAGE_HEADER).i32(0).i32(PACKAGE_HEADER + typePool.size).i32(0).i32(0)
        val body = Bytes().add(typePool).add(keyPool)
        for (type in types) {
            items.filter { it.type == type }.map { it.variant }.distinct().forEach { body.add(typeChunk(type, it, texts, keys)) }
        }
        return chunk(0x0002, Bytes().i32(1), stringPool(texts) + chunk(0x0200, header, body.toByteArray()))
    }

    private fun typeChunk(type: String, variant: Variant, texts: List<String>, keys: List<String>): ByteArray {
        val offsets = Bytes()
        val entries = Bytes()
        val names = names(type)
        for (name in names) {
            val item = items.firstOrNull { it.type == type && it.name == name && it.variant == variant }
            offsets.i32(if (item == null) -1 else entries.size)
            if (item != null) entries.u16(8).u16(0).i32(keys.indexOf(name)).add(encoded(item.value, texts))
        }
        val config = Bytes().i32(64).i32(0)
            .u8(variant.language.getOrNull(0)?.code ?: 0).u8(variant.language.getOrNull(1)?.code ?: 0).zeros(14)
            .u16(variant.sdk).zeros(3).u8(variant.night).zeros(34)
        val header = Bytes().u8(types.indexOf(type) + 1).u8(0).u16(0).i32(names.size)
            .i32(20 + config.size + offsets.size).add(config.toByteArray())
        return chunk(0x0201, header, offsets.toByteArray() + entries.toByteArray())
    }

    private companion object {
        const val PACKAGE_HEADER = 288
    }
}

private fun encoded(value: Value, texts: List<String>): ByteArray =
    Bytes().u16(8).u8(0).u8(value.type).i32(if (value.text != null) texts.indexOf(value.text) else value.data).toByteArray()

/** One element of a layout. Its attributes are Android's own, by name. */
class Element(val name: String, val attributes: Map<String, Value>, val children: List<Element> = emptyList())

fun element(name: String, vararg attributes: Pair<String, Value>, children: List<Element> = emptyList()) =
    Element(name, mapOf(*attributes), children)

/** Writes a compiled XML file. */
object CompiledXml {
    private const val ANDROID = "http://schemas.android.com/apk/res/android"

    fun bytes(root: Element): ByteArray {
        val texts = (listOf(ANDROID) + textsOf(root)).distinct()
        val body = Bytes().add(stringPool(texts))
        write(root, texts, body)
        return Bytes().u16(0x0003).u16(8).i32(8 + body.size).add(body.toByteArray()).toByteArray()
    }

    private fun textsOf(element: Element): List<String> =
        listOf(element.name) + element.attributes.keys + element.attributes.values.mapNotNull { it.text } +
            element.children.flatMap(::textsOf)

    private fun write(element: Element, texts: List<String>, out: Bytes) {
        val place = Bytes().i32(1).i32(-1)
        val start = Bytes().i32(-1).i32(texts.indexOf(element.name)).u16(20).u16(20).u16(element.attributes.size).zeros(6)
        for ((name, value) in element.attributes) {
            start.i32(0).i32(texts.indexOf(name)).i32(value.text?.let(texts::indexOf) ?: -1).add(encoded(value, texts))
        }
        out.add(chunk(0x0102, place, start.toByteArray()))
        element.children.forEach { write(it, texts, out) }
        out.add(chunk(0x0103, place, Bytes().i32(-1).i32(texts.indexOf(element.name)).toByteArray()))
    }
}
