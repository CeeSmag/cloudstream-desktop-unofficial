package android.text

import android.graphics.Color
import android.graphics.Typeface
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.style.URLSpan
import android.text.style.UnderlineSpan

/** Android's small HTML reader: the tags `Html.fromHtml` knows, everything else is left out. */
object Html {
    const val FROM_HTML_MODE_LEGACY = 0
    const val FROM_HTML_MODE_COMPACT = 63

    @JvmStatic
    fun fromHtml(source: String?): Spanned = fromHtml(source, FROM_HTML_MODE_LEGACY)

    @JvmStatic
    fun fromHtml(source: String?, flags: Int): Spanned = Reader(source.orEmpty()).read()

    @JvmStatic
    fun fromHtml(source: String?, flags: Int, images: Any?, tags: Any?): Spanned = fromHtml(source, flags)

    @JvmStatic
    fun escapeHtml(text: CharSequence): String = TextUtils.htmlEncode(text.toString())

    private class Open(val tag: String, val at: Int, val attributes: String)

    private class Reader(private val source: String) {
        private val out = SpannableStringBuilder()
        private val open = ArrayDeque<Open>()

        fun read(): Spanned {
            var at = 0
            for (match in TAG.findAll(source)) {
                text(source.substring(at, match.range.first))
                at = match.range.last + 1
                val name = match.groupValues[2].lowercase()
                if (match.groupValues[1].isEmpty()) start(name, match.groupValues[3]) else end(name)
            }
            text(source.substring(at))
            while (out.isNotEmpty() && out[out.length - 1] == '\n') out.delete(out.length - 1, out.length)
            return out
        }

        private fun text(raw: String) {
            var plain = raw.replace(SPACES, " ")
            if (out.isEmpty() || out[out.length - 1].isWhitespace()) plain = plain.trimStart()
            out.append(ENTITY.replace(plain) { entity(it.groupValues[1]) ?: it.value })
        }

        private fun entity(name: String): String? = when {
            name.startsWith("#x") -> name.drop(2).toIntOrNull(16)?.let(::character)
            name.startsWith("#") -> name.drop(1).toIntOrNull()?.let(::character)
            else -> ENTITIES[name]
        }

        private fun character(code: Int): String? = if (Character.isValidCodePoint(code)) String(Character.toChars(code)) else null

        private fun lines(count: Int) {
            if (out.isEmpty()) return
            var have = 0
            while (have < count && have < out.length && out[out.length - 1 - have] == '\n') have++
            repeat(count - have) { out.append('\n') }
        }

        private fun start(name: String, attributes: String) {
            when (name) {
                "br" -> out.append('\n')
                in BLOCKS -> lines(if (name == "p" || name in HEADINGS) 2 else 1)
            }
            if (name == "li") out.append("\u2022 ")
            open.addLast(Open(name, out.length, attributes))
        }

        private fun end(name: String) {
            val opened = open.lastOrNull { it.tag == name } ?: return
            open.remove(opened)
            for (span in spans(opened)) {
                if (opened.at < out.length) out.setSpan(span, opened.at, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            if (name in BLOCKS) lines(if (name == "p" || name in HEADINGS) 2 else 1)
        }

        private fun spans(opened: Open): List<Any> = when (opened.tag) {
            "b", "strong" -> listOf(StyleSpan(Typeface.BOLD))
            "i", "em", "cite", "dfn" -> listOf(StyleSpan(Typeface.ITALIC))
            "u" -> listOf(UnderlineSpan())
            "s", "strike", "del" -> listOf(StrikethroughSpan())
            "big" -> listOf(RelativeSizeSpan(1.25f))
            "small" -> listOf(RelativeSizeSpan(0.8f))
            "tt", "code" -> listOf(TypefaceSpan("monospace"))
            "a" -> attribute(opened, "href")?.let { listOf(URLSpan(it)) }.orEmpty()
            "font", "span" -> color(opened)?.let { listOf(ForegroundColorSpan(it)) }.orEmpty()
            in HEADINGS -> listOf(
                RelativeSizeSpan(HEADING_SIZES[HEADINGS.indexOf(opened.tag)]),
                StyleSpan(Typeface.BOLD),
            )
            else -> emptyList()
        }

        private fun color(opened: Open): Int? {
            val named = attribute(opened, "color") ?: attribute(opened, "style")?.substringAfter("color:", "")
            return try {
                named?.substringBefore(';')?.trim()?.takeIf { it.isNotEmpty() }?.let(Color::parseColor)
            } catch (_: IllegalArgumentException) {
                null
            }
        }

        private fun attribute(opened: Open, name: String): String? =
            ATTRIBUTE.findAll(opened.attributes).firstOrNull { it.groupValues[1].equals(name, ignoreCase = true) }
                ?.let { it.groupValues[2].ifEmpty { it.groupValues[3].ifEmpty { it.groupValues[4] } } }
    }

    private val TAG = Regex("<(/?)([a-zA-Z][a-zA-Z0-9]*)([^>]*)>")
    private val ATTRIBUTE = Regex("([a-zA-Z-]+)\\s*=\\s*(?:\"([^\"]*)\"|'([^']*)'|([^\\s\"'>]+))")
    private val SPACES = Regex("\\s+")
    private val ENTITY = Regex("&(#?[a-zA-Z0-9]+);")
    private val ENTITIES = mapOf("amp" to "&", "lt" to "<", "gt" to ">", "quot" to "\"", "apos" to "'", "nbsp" to "\u00A0")
    private val HEADINGS = listOf("h1", "h2", "h3", "h4", "h5", "h6")
    private val HEADING_SIZES = listOf(1.5f, 1.4f, 1.3f, 1.2f, 1.1f, 1f)
    private val BLOCKS = setOf("p", "div", "ul", "ol", "li", "blockquote") + HEADINGS
}
