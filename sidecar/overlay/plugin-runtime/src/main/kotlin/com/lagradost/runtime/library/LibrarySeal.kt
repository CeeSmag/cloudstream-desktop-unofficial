package com.lagradost.runtime.library

import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.zip.CRC32

/**
 * What a library is known by: its name, its size and the checksum of its table of contents, in which
 * every class stands with its own size and checksum. (Reading the hundred megabytes themselves would
 * cost each plugin's process a tenth of a second.) Stateless.
 */
internal object LibrarySeal {
    private const val END_BYTES = 22
    private const val END_MARK = 0x06054b50
    private const val TABLE_START = 16

    /** Null for what is not a JAR as [LibraryPacker] writes them: without a comment at the end. */
    fun of(library: File): String? = try {
        RandomAccessFile(library, "r").use { file ->
            val size = file.length()
            tableOf(file, size)?.let { table -> "${library.name} $size ${CRC32().apply { update(table) }.value.toString(radix = 16)}" }
        }
    } catch (_: IOException) {
        null
    }

    private fun tableOf(file: RandomAccessFile, size: Long): ByteArray? {
        if (size < END_BYTES) return null
        val end = ByteBuffer.wrap(read(file, size - END_BYTES, END_BYTES)).order(ByteOrder.LITTLE_ENDIAN)
        val start = Integer.toUnsignedLong(end.getInt(TABLE_START))
        if (end.getInt(0) != END_MARK || start > size - END_BYTES || size - start > Int.MAX_VALUE) return null
        return read(file, start, (size - start).toInt())
    }

    private fun read(file: RandomAccessFile, from: Long, count: Int) = ByteArray(count).also {
        file.seek(from)
        file.readFully(it)
    }
}
