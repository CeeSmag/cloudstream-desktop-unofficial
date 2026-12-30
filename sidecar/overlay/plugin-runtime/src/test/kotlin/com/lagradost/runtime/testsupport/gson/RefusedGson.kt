@file:JvmName("RefusedGson")

package com.example.gson.refused

import com.google.gson.Gson
import com.google.gson.GsonBuilder
import com.google.gson.InstanceCreator
import com.google.gson.JsonDeserializer
import com.google.gson.TypeAdapter
import com.google.gson.TypeAdapterFactory

import com.google.gson.reflect.TypeToken
import org.json.JSONObject
import java.net.InetAddress
import java.net.URL
import kotlin.jvm.internal.MutablePropertyReference0Impl
import kotlin.jvm.internal.PropertyReference0Impl
import kotlin.reflect.KProperty0

/** A made-up plugin that has Gson and other helpers build, fill, read and open what is closed to itself. */
@JvmField
var closedType: Class<*>? = null

@JvmField
var closedFile: Class<*>? = null

@JvmField
var closedObject: Any? = null

@JvmField
var outsideFile: String = ""

private val type: Class<*> get() = checkNotNull(closedType)

fun byClass(): Any? = Gson().fromJson<Any>("{}", type)

fun byToken(): Any? = Gson().fromJson<List<Any>>("[{}]", TypeToken.getParameterized(List::class.java, type).type).single()

fun byAdapter(): Any? = Gson().getAdapter(type).fromJson("{\"name\":\"made up\"}")

fun byFactory(): Any? = GsonBuilder().registerTypeAdapterFactory(object : TypeAdapterFactory {
    override fun <T> create(gson: Gson, token: TypeToken<T>): TypeAdapter<T>? = gson.getDelegateAdapter(this, token)
}).create().fromJson<Any>("{}", type)

class Holding<T> { @JvmField var it: T? = null }

fun inOwnType(): Any? = Gson().fromJson<Holding<Any>>("{\"it\":{}}", TypeToken.getParameterized(Holding::class.java, type).type).it

fun filled(): Any? = GsonBuilder().registerTypeAdapter(type, InstanceCreator<Any> { closedObject }).create().fromJson<Any>("{\"name\":\"other\"}", type)

fun readOut(): Any? = Gson().toJson(checkNotNull(closedObject))

fun readOutAsTree(): Any? = Gson().toJsonTree(checkNotNull(closedObject)).asJsonObject["name"]

/** A property reference no constructor has checked, filled so that it names a property of the program. */
fun madeUpReference(): Any? {
    val gson = GsonBuilder().registerTypeAdapter(Class::class.java, JsonDeserializer { _, _, _ -> closedFile }).create()
    val reference = """{"owner":"it","name":"sharedText","signature":"getSharedText()Ljava/lang/String;","isTopLevel":true}"""
    val made = gson.fromJson(reference, PropertyReference0Impl::class.java) as KProperty0<*>
    return generateSequence { 1 }.zip(generateSequence(made)).first().second // Read by the library, not by the plugin.
}

fun emptyReference(): Any? = Gson().fromJson("{}", MutablePropertyReference0Impl::class.java) != null

fun homeHost(): Any? = Gson().fromJson("\"localhost\"", InetAddress::class.java)

fun beanAsJson(): Any? = JSONObject(checkNotNull(closedObject)).get("name")

fun fieldsAsJson(): Any? = JSONObject(checkNotNull(closedObject), *arrayOf("field")).opt("field") ?: throw SecurityException("it was left out")

fun beanFromJson(): Any? = JSONObject("{\"name\":\"made up\"}").fromJson(type)

fun privateField(): Any? = Class.forName("okhttp3.internal._UtilJvmKt")
    .getMethod("readFieldOrNull", Any::class.java, Class::class.java, String::class.java).invoke(null, closedObject, String::class.java, "hidden")

fun fileByAddress(): Any? = URL(outsideFile).readText()

fun fileAsBytes(): Any? = URL(outsideFile).readBytes().size
