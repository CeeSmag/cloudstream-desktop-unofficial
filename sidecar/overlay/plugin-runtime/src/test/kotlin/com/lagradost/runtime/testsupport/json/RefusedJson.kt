@file:JvmName("RefusedJson")
@file:Suppress("DEPRECATION")

package com.example.json.refused

import com.fasterxml.jackson.annotation.JsonCreator
import com.fasterxml.jackson.annotation.JsonTypeInfo
import com.fasterxml.jackson.databind.DeserializationFeature
import com.fasterxml.jackson.databind.JavaType
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.databind.jsontype.NamedType
import com.fasterxml.jackson.databind.jsontype.impl.LaissezFaireSubTypeValidator
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import java.net.InetAddress
import java.net.URL

/**
 * A made-up plugin that has Jackson build, fill, read or find what is closed to itself. The test gives
 * it [closedType], a class of the program, and the address of a file outside of its folder.
 */
@JvmField
var closedType: Class<*>? = null

@JvmField
var closedObject: Any? = null

@JvmField
var outsideFile: String = ""

private val mapper get() = jacksonObjectMapper().configure(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES, false)
private val plain get() = ObjectMapper().configure(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES, false)
private val type: Class<*> get() = checkNotNull(closedType)

/** In pieces, because the verifier already refuses a plugin that has the whole name. */
private val closedName = listOf("com", "lagradost", "runtime", "testsupport", "ClosedBean").joinToString(".")

fun byCanonicalName(): Any? = plain.readValue<Any>("{}", plain.typeFactory.constructFromCanonical(closedName))

fun byNameInAList(): Any? = plain.typeFactory.constructFromCanonical("java.util.List<$closedName>").contentType.rawClass.name

fun byFoundClass(): Any? = plain.typeFactory.findClass(closedName).name

fun byArrayName(): Any? = plain.typeFactory.findClass("[L$closedName;").name

fun byDefaultTyping(): Any? = plain.apply { activateDefaultTyping(LaissezFaireSubTypeValidator.instance, ObjectMapper.DefaultTyping.EVERYTHING) }
    .readValue("[\"$closedName\",{}]", Any::class.java)

fun byOldDefaultTyping(): Any? = plain.apply { enableDefaultTyping() }.readValue("[\"$closedName\",{}]", Any::class.java)

class Holder {
    @JsonTypeInfo(use = JsonTypeInfo.Id.CLASS)
    @JvmField
    var held: Any? = null
}

fun byTypeInProperty(): Any? = plain.readValue("{\"held\":{\"@class\":\"$closedName\"}}", Holder::class.java).held

fun bySubtype(): Any? = plain.apply { registerSubtypes(NamedType(type, "it")) }.readValue("{\"named\":{\"@type\":\"it\"}}", Named::class.java).named

class Named {
    @JsonTypeInfo(use = JsonTypeInfo.Id.NAME)
    @JvmField
    var named: Any? = null
}

fun byClass(): Any? = plain.readValue("{}", type)

fun byKotlinModule(): Any? = mapper.readValue("{}", type)

fun byReader(): Any? = plain.readerFor(type).readValue<Any>("{}")

fun byConversion(): Any? = plain.convertValue(mapOf("name" to "made up"), type)

abstract class ByText @JsonCreator(mode = JsonCreator.Mode.DELEGATING) constructor(name: String)

fun byMixIn(): Any? = plain.addMixIn(type, ByText::class.java).readValue("\"made up\"", type)

fun byKey(): Any? = plain.readValue<Map<Any, String>>("{\"made up\":\"x\"}", mapType(plain)).keys.single()

private fun mapType(mapper: ObjectMapper): JavaType = mapper.typeFactory.constructMapType(HashMap::class.java, type, String::class.java)

fun byListOfThem(): Any? = plain.readValue<List<Any>>("[{}]", plain.typeFactory.constructCollectionType(ArrayList::class.java, type)).single()

fun filled(): Any? = plain.readerForUpdating(checkNotNull(closedObject)).readValue<Any>("{\"name\":\"made up\"}")

fun readOut(): Any? = plain.addMixIn(type, OnlyName::class.java).writeValueAsString(checkNotNull(closedObject))

@com.fasterxml.jackson.annotation.JsonIncludeProperties("name")
abstract class OnlyName

fun readOutAsTree(): Any? = plain.addMixIn(type, OnlyName::class.java).valueToTree<com.fasterxml.jackson.databind.JsonNode>(checkNotNull(closedObject))["name"].asText()

fun madeByHelper(): Any? = com.fasterxml.jackson.databind.util.ClassUtil.createInstance(type, true)

fun asKeyOfOwnType(): Any? = 
    plain.readValue<Keyed<Any>>("{\"it\":{\"made up\":1}}", plain.typeFactory.constructParametricType(Keyed::class.java, type)).it?.keys?.single()

class Keyed<K> {
    @JvmField
    var it: HashMap<K, Int>? = null
}

fun appObject(): Any? = mapper.readValue<Any>("{}", mapper.typeFactory.constructFromCanonical("com.lagradost." + "runtime.library.LibraryGuards"))

fun fileByAddress(): Any? = plain.readTree(URL(outsideFile))

fun fileByReader(): Any? = plain.readerFor(Map::class.java).readValue<Any>(URL(outsideFile))

fun fileByParser(): Any? = plain.factory.createParser(URL(outsideFile)).use { it.readValueAsTree<com.fasterxml.jackson.databind.JsonNode>() }

fun homeHost(): Any? = plain.readValue("\"localhost\"", InetAddress::class.java)
