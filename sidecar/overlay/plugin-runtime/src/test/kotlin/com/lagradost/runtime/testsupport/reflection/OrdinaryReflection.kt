@file:Suppress("unused", "DEPRECATION")

package com.example.reflection.ordinary

import com.fasterxml.jackson.annotation.JsonProperty
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper
import com.fasterxml.jackson.module.kotlin.readValue
import kotlinx.serialization.json.Json
import kotlinx.serialization.serializer
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine
import kotlin.properties.Delegates
import kotlin.properties.ReadOnlyProperty
import kotlin.properties.ReadWriteProperty
import kotlin.reflect.KFunction
import kotlin.reflect.KMutableProperty1
import kotlin.reflect.KProperty
import kotlin.reflect.KProperty1
import kotlin.reflect.full.callSuspend
import kotlin.reflect.full.companionObjectInstance
import kotlin.reflect.full.createInstance
import kotlin.reflect.full.declaredFunctions
import kotlin.reflect.full.declaredMemberProperties
import kotlin.reflect.full.findAnnotation
import kotlin.reflect.full.instanceParameter
import kotlin.reflect.full.isSubclassOf
import kotlin.reflect.full.memberProperties
import kotlin.reflect.full.primaryConstructor
import kotlin.reflect.full.starProjectedType
import kotlin.reflect.jvm.ExperimentalReflectionOnLambdas
import kotlin.reflect.jvm.isAccessible
import kotlin.reflect.jvm.javaField
import kotlin.reflect.jvm.javaGetter
import kotlin.reflect.jvm.javaMethod
import kotlin.reflect.jvm.jvmErasure
import kotlin.reflect.jvm.kotlinFunction
import kotlin.reflect.jvm.reflect
import kotlin.reflect.typeOf

// A made-up plugin that uses Kotlin's reflection types as plugins do. `KotlinReflectionSandboxTest`
// runs every function that ends in `Works`; each answers `true` when all is as it should be.

data class Item(
    @JsonProperty("title") val name: String,
    @JsonProperty("count") val count: Int = 3,
    var note: String? = null,
) {
    private val secret = "s-$name"
    fun twice() = count * 2
    suspend fun later() = "$name later"

    companion object {
        const val LIMIT = 5
    }
}

open class Settings {
    var size = 1
    lateinit var late: String
    val isReady get() = ::late.isInitialized
}

private class Hidden {
    @JvmField
    var count = 4
}

sealed interface Shape {
    object Round : Shape
    class Square(val side: Int) : Shape
}

object Registry {
    @JvmField
    var number = 7
    val upper by lazy { "UP" }
    var watched: Int by Delegates.observable(0) { property, _, new -> log += "${property.name}=$new" }
    val named by Named()
    val typed by Typed()
    val fromMap: String by mapOf("fromMap" to "value")
    var stored by Stored()
    val log = mutableListOf<String>()
}

val topLevel by Named()

private class Named : ReadOnlyProperty<Any?, String> {
    override fun getValue(thisRef: Any?, property: KProperty<*>) = property.name
}

private class Typed : ReadOnlyProperty<Any?, String> {
    override fun getValue(thisRef: Any?, property: KProperty<*>) = "${property.name}: ${property.returnType}"
}

private class Stored : ReadWriteProperty<Any?, String> {
    private val values = HashMap<KProperty<*>, String>()
    override fun getValue(thisRef: Any?, property: KProperty<*>) = values[property] ?: "none"
    override fun setValue(thisRef: Any?, property: KProperty<*>, value: String) {
        values[property] = value
    }
}

fun double(value: Int) = value * 2

fun delegatesWorks(): Boolean {
    Registry.watched = 4
    Registry.stored = "kept"
    val local by Named()
    return Registry.upper == "UP" && Registry.log.last() == "watched=4" && Registry.named == "named" && topLevel == "topLevel" &&
        Registry.typed == "typed: kotlin.String" && Registry.fromMap == "value" && Registry.stored == "kept" && local == "local"
}

fun functionReferencesWorks(): Boolean {
    val item = Item("a")
    val make: (String, Int, String?) -> Item = ::Item
    return listOf(1, 2).map(::double) == listOf(2, 4) && listOf(item).map(Item::twice) == listOf(6) &&
        item::twice.invoke() == 6 && make("b", 1, null).name == "b" && ::double.name == "double" &&
        ::double == ::double && ::double.call(4) == 8 && Item::twice.call(item) == 6
}

fun propertyReferencesWorks(): Boolean {
    val item = Item("a")
    Item::note.set(item, "n")
    val bound = item::note
    bound.set("m")
    val settings = Settings()
    val before = settings.isReady
    settings.late = "x"
    return Item::name.get(item) == "a" && listOf(item).map(Item::count) == listOf(3) && Item::name.name == "name" &&
        item.note == "m" && !before && settings.isReady && Item::note.getter.call(item) == "m" && Item::note.returnType.isMarkedNullable
}

fun ownTopLevelReferencesWorks(): Boolean = ::topLevel.get() == "topLevel" && ::topLevel.getter.call() == "topLevel"

fun classLiteralsWorks(): Boolean = Item::class.simpleName == "Item" && Item::class.java.simpleName == "Item" &&
    Item("a")::class == Item::class && Item::class.isInstance(Item("a")) && Item::class.isData && Shape::class.isSealed &&
    Item::class.qualifiedName!!.endsWith(".Item") && Item::class.isSubclassOf(Any::class) && Item::class.starProjectedType.jvmErasure == Item::class

fun typeOfWorks(): Boolean {
    val type = typeOf<List<Item>>()
    return type.classifier == List::class && type.arguments.single().type?.classifier == Item::class && "$type".endsWith("Item>")
}

fun jacksonWorks(): Boolean {
    val mapper = jacksonObjectMapper()
    val item = mapper.readValue<Item>("""{"title":"x","note":"y"}""")
    val many = mapper.readValue<List<Item>>("""[{"title":"x","count":9}]""")
    return item == Item("x", 3, "y") && many.single().count == 9 && """"title":"x"""" in mapper.writeValueAsString(item)
}

fun serializationWorks(): Boolean =
    Json.decodeFromString(serializer(typeOf<Map<String, List<Int>>>()), """{"a":[1,2]}""") == mapOf("a" to listOf(1, 2))

fun ownPropertiesWorks(): Boolean {
    val item = Item("a", 2, "n")
    val values = Item::class.memberProperties.filter { it.name != "secret" }.associate { it.name to it.get(item) }
    val secret = Item::class.declaredMemberProperties.first { it.name == "secret" }.apply { isAccessible = true }
    @Suppress("UNCHECKED_CAST")
    val note = Item::class.memberProperties.first { it.name == "note" } as KMutableProperty1<Item, Any?>
    note.set(item, "z")
    note.setter.call(item, "${item.note}!")
    return values == mapOf("name" to "a", "count" to 2, "note" to "n") && secret.get(item) == "s-a" && item.note == "z!" &&
        Item::class.memberProperties.size == 4 && (secret as KProperty1<Item, *>).getter(item) == "s-a"
}

fun ownConstructorWorks(): Boolean {
    val make = Item::class.primaryConstructor!!
    val byDefault = make.callBy(mapOf(make.parameters.first { it.name == "name" } to "d"))
    return byDefault == Item("d") && make.call("e", 1, null) == Item("e", 1) && Item::class.constructors.size == 1 &&
        Settings::class.createInstance().size == 1
}

fun ownCopyWorks(): Boolean {
    val copy = Item::class.declaredFunctions.first { it.name == "copy" }
    val changed = copy.callBy(mapOf(copy.instanceParameter!! to Item("a", 8), copy.parameters.first { it.name == "name" } to "b"))
    return changed == Item("b", 8)
}

fun ownObjectsWorks(): Boolean = Registry::class.objectInstance === Registry && Item::class.companionObjectInstance === Item.Companion &&
    Shape::class.sealedSubclasses.mapNotNull { it.objectInstance } == listOf(Shape.Round) && Item::class.nestedClasses.size == 1

fun ownAnnotationsWorks(): Boolean = Item::class.primaryConstructor!!.parameters[1].findAnnotation<JsonProperty>()?.value == "count"

fun ownJavaMembersWorks(): Boolean {
    val item = Item("a")
    return Item::name.javaGetter!!.invoke(item) == "a" && Item::count.javaField!!.apply { isAccessible = true }.getInt(item) == 3 &&
        Item::twice.javaMethod!!.kotlinFunction == Item::twice && Registry::class.java.getField("number").getInt(null) == 7 &&
        Settings::class.java.newInstance().size == 1
}

fun ownHiddenClassesWorks(): Boolean {
    val made = Hidden::class.java.newInstance()
    val count = Hidden::class.java.getDeclaredField("count")
    count.setInt(made, count.getInt(made) + 1)
    return made.count == 5
}

fun ownSuspendFunctionWorks(): Boolean {
    var answer: Any? = null
    val start: suspend () -> Any? = { Item::later.callSuspend(Item("a")) }
    start.startCoroutine(Continuation(EmptyCoroutineContext) { answer = it.getOrThrow() })
    return answer == "a later"
}

fun openLibraryClassesWorks(): Boolean {
    val text = String::class.members.map { it.name }
    val add = ArrayList::class.members.first { it.name == "add" && it.parameters.size == 2 }
    val list = arrayListOf("a")
    add.call(list, "b")
    return "length" in text && "plus" in text && list == listOf("a", "b") && String::length.get("abc") == 3
}

fun openAppClassesWorks(): Boolean {
    val quality = com.lagradost.cloudstream3.SearchQuality::class
    val file = com.lagradost.cloudstream3.SubtitleFile::class
    val make: KFunction<Any> = file.constructors.first { it.parameters.size >= 2 }
    return quality.java.isEnum && file.memberProperties.any { it.name == "url" } && make.parameters.any { it.name == "url" }
}

@OptIn(ExperimentalReflectionOnLambdas::class)
fun lambdaDescriptionWorks(): Boolean {
    val described = { number: Int -> "$number" }.reflect()
    return described == null || described.parameters.size == 1
}
