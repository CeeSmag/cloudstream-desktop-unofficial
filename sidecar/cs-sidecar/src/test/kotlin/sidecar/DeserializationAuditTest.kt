package sidecar

import com.fasterxml.jackson.databind.JsonMappingException
import com.lagradost.cloudstream3.mapper
import com.lagradost.nicehttp.ResponseParser
import java.io.ByteArrayOutputStream
import java.io.PrintStream
import kotlin.reflect.KClass
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

data class SampleMeta(val season: Int, val title: String)

class DeserializationAuditTest {
    private fun captureErr(block: () -> Unit): String {
        val previous = System.err
        val buffer = ByteArrayOutputStream()
        System.setErr(PrintStream(buffer, true, "UTF-8"))
        try {
            block()
        } finally {
            System.setErr(previous)
        }
        return buffer.toString("UTF-8")
    }

    private val rawParser = object : ResponseParser {
        override fun <T : Any> parse(text: String, kClass: KClass<T>): T =
            mapper.readValue(text, kClass.java)

        override fun <T : Any> parseSafe(text: String, kClass: KClass<T>): T? =
            runCatching { parse(text, kClass) }.getOrNull()

        override fun writeValueAsString(obj: Any): String = mapper.writeValueAsString(obj)
    }

    @Test
    fun parseSafeLogsWarningOnFailureAndDeduplicatesIdenticalErrors() {
        DeserializationAudit.resetForTests()
        val wrapped = DeserializationAudit.wrapResponseParser(rawParser)

        val output = captureErr {
            val ok = wrapped.parseSafe("""{"season":2,"title":"Arc Two"}""", SampleMeta::class)
            assertNotNull(ok)
            assertEquals(2, ok.season)

            assertNull(wrapped.parseSafe("   ", SampleMeta::class))
            assertNull(wrapped.parseSafe("<html><body>Blocked</body></html>", SampleMeta::class))
            assertNull(wrapped.parseSafe("<html><body>Blocked again</body></html>", SampleMeta::class))
        }

        val warnings = output.lines().filter { it.contains("plugin JSON parseSafe failed") }
        assertEquals(1, warnings.size, "identical parseSafe failure should be logged once, got: $output")
        assertTrue(warnings.first().contains("target=SampleMeta"))
        assertTrue(warnings.first().contains("shape=html_or_xml"))
    }

    @Test
    fun mapperProblemHandlerLogsSchemaMismatchWithoutAlteringException() {
        DeserializationAudit.resetForTests()
        val isolated = mapper.copy()
        val seen = mutableListOf<String>()
        isolated.addHandler(LoggingProblemHandler { _, message -> seen.add(message) })

        assertFailsWith<JsonMappingException> {
            isolated.readValue("""{"season":"not-a-number","title":"Arc Two"}""", SampleMeta::class.java)
        }

        assertEquals(1, seen.size, "expected one deserialization problem warning, got: $seen")
        assertTrue(seen.first().contains("field=season"), "got: ${seen.first()}")
        assertFalse(seen.first().contains("not-a-number"), "warning must not leak raw body values")
    }
}
