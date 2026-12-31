package sidecar.plugindata

import com.fasterxml.jackson.databind.JsonNode

/**
 * Reads a [DataPage] as `replyMapper` writes it. That mapper cannot make Kotlin's objects, because the
 * library for it would come with all of Kotlin's reflection. Whatever is missing or of another kind fails:
 * the page may come from where untrusted plugins write.
 */
internal object DataPages {
    /** @throws IllegalArgumentException when it is not such a page */
    fun read(page: JsonNode): DataPage = DataPage(
        opened = page.list("opened").map { it.requireText("opened") }.toSet(),
        settings = page.list("settings").map { StoredSetting(it.text("key"), it.text("value"), it.flag("onlyIfMissing")) },
        files = page.list("files").map { FilePart(it.text("path"), it.number("offset"), it.text("base64"), it.flag("last")) },
        done = page.flag("done"),
    )

    private fun JsonNode.list(name: String): JsonNode = part(name, JsonNode::isArray)

    private fun JsonNode.text(name: String): String = part(name, JsonNode::isTextual).textValue()

    private fun JsonNode.flag(name: String): Boolean = part(name, JsonNode::isBoolean).booleanValue()

    private fun JsonNode.number(name: String): Long =
        part(name) { it.isIntegralNumber && it.canConvertToLong() }.longValue()

    private fun JsonNode.requireText(name: String): String = textValue() ?: throw malformed(name)

    private fun JsonNode.part(name: String, isRight: (JsonNode) -> Boolean): JsonNode =
        this[name]?.takeIf(isRight) ?: throw malformed(name)

    private fun malformed(name: String) = IllegalArgumentException("a page of stored data without a proper $name")
}
