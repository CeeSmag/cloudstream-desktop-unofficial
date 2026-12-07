package sidecar

import com.fasterxml.jackson.core.JsonParser
import com.fasterxml.jackson.core.JsonToken
import com.fasterxml.jackson.databind.DeserializationContext
import com.fasterxml.jackson.databind.JavaType
import com.fasterxml.jackson.databind.deser.DeserializationProblemHandler
import com.fasterxml.jackson.databind.deser.ValueInstantiator
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.insecureApp
import com.lagradost.cloudstream3.mapper
import com.lagradost.nicehttp.ResponseParser
import java.util.Collections
import java.util.concurrent.ConcurrentHashMap
import kotlin.reflect.KClass

/** Cap on distinct warning signatures remembered so long sessions stay memory-bounded. */
private const val MAX_DEDUP_KEYS = 256

/** Longest single exception message fragment written to the warning log. */
private const val MAX_ERROR_LEN = 220

/**
 * Installs passive logging hooks on the shared plugin JSON deserialization entry points so
 * swallowed failures inside `parsedSafe<T>()` and `AppUtils.tryParseJson<T>()` leave a clear
 * warning in the logs without changing return values or throwing behavior.
 */
object DeserializationAudit {
    private val seen = Collections.newSetFromMap(ConcurrentHashMap<String, Boolean>())
    @Volatile
    private var installed = false

    fun install() {
        if (installed) return
        installed = true
        installOnMapper()
        installOnRequests()
    }

    internal fun installOnMapper() {
        mapper.addHandler(LoggingProblemHandler(::recordWarning))
    }

    internal fun installOnRequests() {
        wrapParser({ app.responseParser }, { app.responseParser = it })
        wrapParser({ insecureApp.responseParser }, { insecureApp.responseParser = it })
    }

    internal fun wrapResponseParser(delegate: ResponseParser): ResponseParser {
        if (delegate is LoggingResponseParser) return delegate
        return LoggingResponseParser(delegate, ::recordWarning)
    }

    internal fun resetForTests() {
        seen.clear()
    }

    private fun wrapParser(getter: () -> ResponseParser?, setter: (ResponseParser) -> Unit) {
        val current = getter() ?: return
        if (current !is LoggingResponseParser) {
            setter(LoggingResponseParser(current, ::recordWarning))
        }
    }

    private fun recordWarning(signature: String, message: String) {
        if (seen.size >= MAX_DEDUP_KEYS && signature !in seen) {
            seen.clear()
        }
        if (seen.add(signature)) {
            SidecarLog.warn(message)
        }
    }
}

private class LoggingResponseParser(
    private val delegate: ResponseParser,
    private val warn: (signature: String, message: String) -> Unit,
) : ResponseParser {
    override fun <T : Any> parse(text: String, kClass: KClass<T>): T =
        delegate.parse(text, kClass)

    override fun <T : Any> parseSafe(text: String, kClass: KClass<T>): T? {
        if (text.isBlank()) return null
        return try {
            delegate.parse(text, kClass)
        } catch (failure: Exception) {
            val target = kClass.simpleName ?: kClass.java.name
            val kind = failure.javaClass.simpleName
            val detail = sanitizeError(failure.message)
            val shape = bodyShape(text)
            val signature = "parseSafe|$target|$kind|$shape|${detail.take(80)}"
            warn(
                signature,
                "plugin JSON parseSafe failed target=$target error=$kind: $detail (body_len=${text.length}, shape=$shape)",
            )
            null
        }
    }

    override fun writeValueAsString(obj: Any): String = delegate.writeValueAsString(obj)
}

/**
 * Passive Jackson handler that logs type/schema mismatches on valid JSON (including direct
 * `AppUtils.tryParseJson` / `mapper.readValue` calls) while always returning [NOT_HANDLED].
 */
internal class LoggingProblemHandler(
    private val warn: (signature: String, message: String) -> Unit,
) : DeserializationProblemHandler() {
    override fun handleUnexpectedToken(
        ctxt: DeserializationContext?,
        targetType: JavaType?,
        t: JsonToken?,
        p: JsonParser?,
        failureMsg: String?,
    ): Any {
        report("unexpected_token", targetType?.rawClass?.simpleName, p, "token=$t ${sanitizeError(failureMsg)}")
        return NOT_HANDLED
    }

    override fun handleWeirdStringValue(
        ctxt: DeserializationContext?,
        targetType: Class<*>?,
        valueToConvert: String?,
        failureMsg: String?,
    ): Any {
        report("weird_string", targetType?.simpleName, ctxt?.parser, sanitizeError(failureMsg))
        return NOT_HANDLED
    }

    override fun handleWeirdNumberValue(
        ctxt: DeserializationContext?,
        targetType: Class<*>?,
        valueToConvert: Number?,
        failureMsg: String?,
    ): Any {
        report("weird_number", targetType?.simpleName, ctxt?.parser, sanitizeError(failureMsg))
        return NOT_HANDLED
    }

    override fun handleInstantiationProblem(
        ctxt: DeserializationContext?,
        instClass: Class<*>?,
        argument: Any?,
        t: Throwable?,
    ): Any {
        val reason = t?.let { "${it.javaClass.simpleName}: ${sanitizeError(it.message)}" } ?: "instantiation failed"
        report("instantiation", instClass?.simpleName, ctxt?.parser, reason)
        return NOT_HANDLED
    }

    override fun handleMissingInstantiator(
        ctxt: DeserializationContext?,
        instClass: Class<*>?,
        valueInsta: ValueInstantiator?,
        p: JsonParser?,
        msg: String?,
    ): Any {
        report("missing_instantiator", instClass?.simpleName, p, sanitizeError(msg))
        return NOT_HANDLED
    }

    private fun report(kind: String, target: String?, parser: JsonParser?, reason: String) {
        val typeName = target ?: "unknown"
        val field = parser?.parsingContext?.currentName ?: "<root>"
        val signature = "jackson|$kind|$typeName|$field"
        warn(
            signature,
            "plugin JSON deserialization problem kind=$kind target=$typeName field=$field reason=$reason",
        )
    }
}

internal fun bodyShape(text: String): String {
    val trimmed = text.trimStart()
    return when {
        trimmed.isEmpty() -> "empty"
        trimmed.startsWith("{") -> "json_object"
        trimmed.startsWith("[") -> "json_array"
        trimmed.startsWith("<") -> "html_or_xml"
        else -> "other"
    }
}

private fun sanitizeError(message: String?): String {
    if (message.isNullOrBlank()) return "no message"
    val firstLine = message.lineSequence().firstOrNull().orEmpty().trim()
    val redacted = firstLine.replace(Regex("https?://\\S+")) { match -> redactUrlForLog(match.value) }
    return redacted.take(MAX_ERROR_LEN)
}
