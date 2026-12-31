package sidecar

import com.fasterxml.jackson.annotation.JsonProperty
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import com.lagradost.cloudstream3.SearchResponse
import java.io.File
import java.util.zip.ZipFile
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The app reads replies by the names of their properties, so these must stay the ones Kotlin gives them. */
class ReplyMapperTest {

    /**
     * Every class of the library and of this program is asked for, not only those in a reply today:
     * one that is added later is in here by itself. (So is a value class: Kotlin writes one without a
     * name of its own, which the mapper does not know, but none is in a reply.)
     */
    @Test
    fun `every class keeps the names of its properties`() {
        val kotlin = jacksonObjectMapper()
        val classes = classesBeside(SearchResponse::class.java) + classesBeside(ProviderInfo::class.java)

        val asked = classes.mapNotNull { type -> kotlin.namesIn(type)?.let { type to it } }
        val different = asked.filter { (type, names) -> replyMapper.namesIn(type) != names }

        assertTrue(asked.size >= LEAST_CLASSES, "asked for ${asked.size} classes only")
        assertEquals(emptyList(), different.map { (type, names) -> "${type.name}: $names, now ${replyMapper.namesIn(type)}" })
    }

    @Test
    fun `the kinds of names that differ from a Java bean's`() {
        assertEquals(setOf("isLive", "issue", "wait"), namesWritten(OddNames(isLive = true, issue = "no", Seconds(3))))
        assertEquals(setOf("other_name"), namesWritten(Renamed("x")))
    }

    private fun namesWritten(reply: Any): Set<String> {
        val written = replyMapper.readTree(replyMapper.writeValueAsString(reply))
        assertEquals(jacksonObjectMapper().readTree(jacksonObjectMapper().writeValueAsString(reply)), written)
        return written.fieldNames().asSequence().toSet()
    }

    @JvmInline
    value class Seconds(val count: Int)

    class OddNames(val isLive: Boolean, val issue: String, val wait: Seconds)

    /** Apart from the value class: beside one, Kotlin puts the annotation where neither mapper finds it. */
    class Renamed(@param:JsonProperty("other_name") val named: String)

    /** Null for a class that cannot be written: a lambda, a class whose library is not there. */
    private fun ObjectMapper.namesIn(type: Class<*>): Set<String>? = runCatching {
        serializerProviderInstance.findTypedValueSerializer(type, true, null).properties().asSequence().map { it.name }.toSet()
    }.getOrNull()

    private fun classesBeside(type: Class<*>): List<Class<*>> {
        val place = File(type.protectionDomain.codeSource.location.toURI())
        val files = if (place.isDirectory) place.walk().map { it.relativeTo(place).invariantSeparatorsPath }.toList() else entriesOf(place)
        return files.filter { it.endsWith(".class") && !it.startsWith("META-INF") }
            .mapNotNull { runCatching { Class.forName(it.removeSuffix(".class").replace('/', '.'), false, type.classLoader) }.getOrNull() }
    }

    private fun entriesOf(jar: File) = ZipFile(jar).use { zip -> zip.entries().asSequence().map { it.name }.toList() }

    private companion object {
        const val LEAST_CLASSES = 1_000
    }
}
