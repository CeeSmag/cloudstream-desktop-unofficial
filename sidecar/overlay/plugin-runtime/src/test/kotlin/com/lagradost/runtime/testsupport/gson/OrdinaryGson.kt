@file:JvmName("OrdinaryGson")

package com.example.gson.ordinary

import com.google.gson.Gson
import com.google.gson.GsonBuilder
import com.google.gson.JsonDeserializer
import com.google.gson.JsonParser
import com.google.gson.TypeAdapter
import com.google.gson.annotations.JsonAdapter
import com.google.gson.annotations.SerializedName
import com.google.gson.reflect.TypeToken
import com.google.gson.stream.JsonReader
import com.google.gson.stream.JsonWriter
import org.json.JSONArray
import org.json.JSONObject
import java.util.Date

/** A made-up plugin that uses Gson and org.json as plugins do. */

/** No constructor without arguments, so Gson makes it without one. */
data class Film(@SerializedName("id") val number: Int, val title: String?, val tags: List<String>, val sources: Map<String, Source>?, val level: Level?)

data class Source(val file: String, val quality: Long)

enum class Level { @SerializedName("low") LOW, HIGH }

private const val FILM = """{"id":7,"title":"Example","tags":["a","b"],"sources":{"hd":{"file":"f","quality":1080}},"level":"low","more":1}"""

fun dataClass(): Boolean = Gson().fromJson(FILM, Film::class.java) == Film(7, "Example", listOf("a", "b"), mapOf("hd" to Source("f", 1080)), Level.LOW)

fun writtenAndReadBack(): Boolean = Gson().run { fromJson(toJson(fromJson(FILM, Film::class.java)), Film::class.java) == fromJson(FILM, Film::class.java) }

fun listByToken(): Boolean = Gson().fromJson<List<Film>>("[$FILM]", object : TypeToken<List<Film>>() {}.type).single().number == 7

fun mapByToken(): Boolean = Gson().fromJson("""{"a":[1.5]}""", object : TypeToken<Map<String, List<Double>>>() {}) == mapOf("a" to listOf(1.5))

class Bean {
    var name = "default"
    var count = 3
    @Transient
    var skipped = "kept"
    private val secret: String? = null
    fun hasSecret() = secret != null
}

fun withConstructor(): Boolean = Gson().fromJson("""{"name":"n","secret":"s","skipped":"x"}""", Bean::class.java).run { name == "n" && count == 3 && skipped == "kept" && hasSecret() }

class Upper : TypeAdapter<String>() {
    override fun write(out: JsonWriter, value: String?) { out.value(value?.lowercase()) }
    override fun read(input: JsonReader): String = input.nextString().uppercase()
}

class Loud(@JsonAdapter(Upper::class) val text: String)

fun ownAdapter(): Boolean = Gson().fromJson("""{"text":"abc"}""", Loud::class.java).text == "ABC" && Gson().toJson(Loud("X")) == """{"text":"x"}"""

fun ownDeserializer(): Boolean = GsonBuilder().registerTypeAdapter(Source::class.java, JsonDeserializer { json, _, _ -> Source(json.asString, 1) }).create()
    .fromJson("[\"f\"]", Array<Source>::class.java).single() == Source("f", 1)

fun treeOfNodes(): Boolean = JsonParser.parseString(FILM).asJsonObject["sources"].asJsonObject["hd"].asJsonObject["quality"].asInt == 1080

fun looseValues(): Boolean = Gson().fromJson("""{"a":[1,"b",{"c":null}]}""", Any::class.java) is Map<*, *> && Gson().toJson(mapOf("a" to Date(0))).contains("1970")

class Node(val value: Int, val next: Node?)

fun nested(): Boolean = Gson().fromJson("""{"value":1,"next":{"value":2}}""", Node::class.java).next?.value == 2

fun jsonObjects(): Boolean = JSONObject(FILM).run {
    getInt("id") == 7 && getJSONArray("tags").getString(1) == "b" && optString("none", "-") == "-" && getJSONObject("sources").getJSONObject("hd").getLong("quality") == 1080L
}

class Shown(private val name: String) {
    fun getName() = name
    fun isGood() = true
}

fun ownBeanAsJson(): Boolean = JSONObject(Shown("n")).run { getString("name") == "n" && getBoolean("good") } && JSONObject(mapOf("a" to listOf(1))).toString() == """{"a":[1]}"""

fun ownEnum(): Boolean = JSONObject("""{"l":"HIGH"}""").getEnum(Level::class.java, "l") == Level.HIGH

fun jsonArrays(): Boolean = JSONArray(listOf(Shown("x"), Shown("y"))).getJSONObject(1).getString("name") == "y"
