@file:JvmName("OrdinaryJson")

package com.example.json.ordinary

import com.fasterxml.jackson.annotation.JsonAnySetter
import com.fasterxml.jackson.annotation.JsonCreator
import com.fasterxml.jackson.annotation.JsonIgnore
import com.fasterxml.jackson.annotation.JsonProperty
import com.fasterxml.jackson.annotation.JsonSubTypes
import com.fasterxml.jackson.annotation.JsonTypeInfo
import com.fasterxml.jackson.annotation.JsonUnwrapped
import com.fasterxml.jackson.annotation.JsonValue
import com.fasterxml.jackson.core.JsonParser
import com.fasterxml.jackson.core.type.TypeReference
import com.fasterxml.jackson.databind.DeserializationContext
import com.fasterxml.jackson.databind.DeserializationFeature
import com.fasterxml.jackson.databind.JsonDeserializer
import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.databind.annotation.JsonDeserialize
import com.fasterxml.jackson.databind.annotation.JsonPOJOBuilder
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import com.fasterxml.jackson.module.kotlin.readValue
import com.lagradost.cloudstream3.SearchQuality
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.utils.AppUtils.parseJson
import com.lagradost.cloudstream3.utils.AppUtils.toJson
import com.lagradost.cloudstream3.utils.AppUtils.tryParseJson
import java.util.Date

/** A made-up plugin that reads and writes JSON as plugins do, with the shared mapper and with its own. */

private val own: ObjectMapper = jacksonObjectMapper().configure(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES, false)

data class Film(
    @JsonProperty("id") val id: Int,
    @JsonProperty("title") val title: String?,
    val year: Int? = 1999,
    val tags: List<String> = emptyList(),
    @JsonProperty("sources") val sources: Map<String, Source> = emptyMap(),
    val type: TvType = TvType.Movie,
)

data class Source(val file: String, val quality: Long = 720L)

private const val FILM = """{"id":7,"title":"Example Film","tags":["a","b"],"sources":{"hd":{"file":"https://example.test/a","quality":1080}},"type":"Anime","more":1}"""

fun sharedMapper(): Boolean = parseJson<Film>(FILM).run {
    id == 7 && title == "Example Film" && year == 1999 && tags == listOf("a", "b") && sources["hd"] == Source("https://example.test/a", 1080) && type == TvType.Anime
}

fun ownMapper(): Boolean = own.readValue<Film>(FILM) == parseJson<Film>(FILM)

fun badAnswer(): Boolean = tryParseJson<Film>("""{"id":"no number"}""") == null && tryParseJson<Film>("<html>") == null

fun writtenAndReadBack(): Boolean = parseJson<Film>(parseJson<Film>(FILM).toJson()) == parseJson<Film>(FILM)

fun listsAndMaps(): Boolean = parseJson<List<Film>>("[$FILM,$FILM]").size == 2 &&
    own.readValue("""{"a":[1,2]}""", object : TypeReference<Map<String, List<Int>>>() {}) == mapOf("a" to listOf(1, 2))

fun treeOfNodes(): Boolean {
    val tree: JsonNode = own.readTree(FILM)
    return tree["sources"]["hd"]["quality"].asInt() == 1080 && own.treeToValue(tree, Film::class.java).id == 7 && own.valueToTree<JsonNode>(Source("x")).size() == 2
}

@JsonTypeInfo(use = JsonTypeInfo.Id.NAME, property = "kind")
@JsonSubTypes(JsonSubTypes.Type(Shape.Circle::class, name = "circle"), JsonSubTypes.Type(Shape.Square::class, name = "square"))
sealed class Shape {
    data class Circle(val radius: Int) : Shape()
    data class Square(val side: Int) : Shape()
}

fun ownTypesByName(): Boolean = own.readValue<List<Shape>>("""[{"kind":"circle","radius":2},{"kind":"square","side":3}]""") == listOf(Shape.Circle(2), Shape.Square(3)) &&
    own.writeValueAsString(Shape.Circle(2) as Shape) == """{"kind":"circle","radius":2}"""

fun knownTypesByClass(): Boolean {
    val typed = own.copy().apply { activateDefaultTyping(polymorphicTypeValidator, ObjectMapper.DefaultTyping.JAVA_LANG_OBJECT) }
    val read = typed.readValue("""["java.util.ArrayList",["a",["java.lang.Long",5]]]""", Any::class.java)
    return read == listOf("a", 5L)
}

class Reversed(val text: String)

class ReversedReader : JsonDeserializer<Reversed>() {
    override fun deserialize(parser: JsonParser, context: DeserializationContext) = Reversed(parser.text.reversed())
}

class Card(@JsonDeserialize(using = ReversedReader::class) val code: Reversed)

fun ownDeserializer(): Boolean = own.readValue<Card>("""{"code":"cba"}""").code.text == "abc"

class Point private constructor(val x: Int, val y: Int) {
    companion object {
        @JvmStatic
        @JsonCreator
        fun of(text: String): Point = text.split(",").let { Point(it[0].toInt(), it[1].toInt()) }
    }
}

fun ownFactory(): Boolean = own.readValue<List<Point>>("""["1,2"]""").single().run { x == 1 && y == 2 }

@JsonDeserialize(builder = Built.Builder::class)
class Built private constructor(val name: String) {
    @JsonPOJOBuilder(withPrefix = "")
    class Builder {
        private var name = ""
        fun name(name: String) = apply { this.name = name }
        fun build() = Built(name)
    }
}

fun ownBuilder(): Boolean = own.readValue<Built>("""{"name":"n"}""").name == "n"

class Bean {
    var name: String? = null
    var next: Bean? = null

    @JsonIgnore
    var secret: String = "kept"

    @JvmField
    var count = 0
    private val extras = HashMap<String, Any?>()

    @JsonAnySetter
    fun extra(key: String, value: Any?) { extras[key] = value }
    fun hasExtra(key: String) = key in extras
}

fun ownBean(): Boolean = own.readValue<Bean>("""{"name":"a","count":3,"next":{"name":"b"},"odd":1}""").run {
    name == "a" && count == 3 && next?.name == "b" && hasExtra("odd") && "secret" !in own.writeValueAsString(this)
}

fun updated(): Boolean = Bean().also { own.readerForUpdating(it).readValue<Bean>("""{"name":"later"}""") }.name == "later"

@JvmInline
value class Id(val value: String)

data class WithId(val id: Id, val other: Id?)

fun valueClass(): Boolean = own.writeValueAsString(WithId(Id("a"), null)).contains("\"a\"")

enum class Level(@get:JsonValue val number: Int) { LOW(1), HIGH(2) }

fun enums(): Boolean = own.readValue<List<Level>>("[2,1]") == listOf(Level.HIGH, Level.LOW) && own.readValue<Map<SearchQuality, Int>>("""{"HD":1}""").values.single() == 1

class Outer(@field:JsonUnwrapped val inner: Source = Source("f"), val pair: Pair<String, Int> = "a" to 1)

fun unwrappedAndPairs(): Boolean = own.writeValueAsString(Outer()).let { """"file":"f"""" in it && """"first":"a"""" in it } &&
    own.readValue<Pair<String, Int>>("""{"first":"b","second":2}""") == ("b" to 2)

class Times(val at: Date, val link: java.net.URI, val id: java.util.UUID)

fun libraryTypes(): Boolean = own.readValue<Times>("""{"at":0,"link":"https://example.test/","id":"00000000-0000-0001-0000-000000000002"}""").run {
    at.time == 0L && link.host == "example.test" && id.mostSignificantBits == 1L
}

abstract class Renamed { @get:JsonProperty("datei") abstract val file: String }

fun ownMixIn(): Boolean = own.copy().addMixIn(Source::class.java, Renamed::class.java).writeValueAsString(Source("x")).contains("\"datei\":\"x\"")

fun converted(): Boolean = own.convertValue(mapOf("file" to "f", "quality" to 5), Source::class.java) == Source("f", 5)
