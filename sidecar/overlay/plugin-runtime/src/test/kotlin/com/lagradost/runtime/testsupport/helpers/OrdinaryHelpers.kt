@file:JvmName("OrdinaryHelpers")
@file:Suppress("INVISIBLE_MEMBER", "INVISIBLE_REFERENCE")

package com.example.helpers.ordinary

import androidx.compose.runtime.reflect.ComposableInfo
import androidx.compose.runtime.reflect.ComposableMethod
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.module.kotlin.readValue
import com.fasterxml.jackson.module.kotlin.registerKotlinModule
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.serialization.KSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.serializer
import okhttp3.Cache
import okhttp3.OkHttpClient
import org.mozilla.javascript.Context
import org.mozilla.javascript.Kit
import java.io.File
import java.io.IOException
import kotlin.jvm.internal.Intrinsics

/** A made-up plugin that uses the same helpers as ordinary plugins and libraries do. */

fun openClassByName(): Boolean = Kit.classOrNull("org.jsoup.Jsoup")?.simpleName == "Jsoup" && Kit.classOrNull("made.up.Nothing") == null

fun openClassIsThere(): Boolean {
    Intrinsics.checkHasClass("okhttp3/OkHttpClient")
    return runCatching { Intrinsics.checkHasClass("made/up/Nothing") }.exceptionOrNull() is ClassNotFoundException
}

fun classOfScript(): Boolean {
    val context = Context.enter()
    try {
        val code = "new java.util.ArrayList(java.util.Arrays.asList('a', 'b')).size() + java.util.Map.Entry.comparingByKey().toString().length"
        return Context.toNumber(context.evaluateString(context.initStandardObjects(), code, "made-up", 1, null)) >= 2
    } finally {
        Context.exit()
    }
}

/** Compiling one with branches has the compiler look its own classes up. */
fun compiledBranches(): Boolean = listOf(-1, 9).all { level ->
    val context = Context.enter()
    try {
        context.optimizationLevel = level
        val code = "var t = null; for (var i = 0; i < 5; i++) { t = i % 2 ? new Date(0) : (t ? [i] : { a: i }); try { t.x(); } catch (e) { t = e; } } typeof t"
        context.evaluateString(context.initStandardObjects(), code, "made-up", 1, null) == "object"
    } finally {
        Context.exit()
    }
}

class OwnTarget {
    fun number(): Int = 7
}

fun ownMethodOfCompose(): Boolean =
    ComposableMethod(OwnTarget::class.java.getMethod("number"), ComposableInfo(true, 0, 0, 0)).invoke(nothing(), OwnTarget()) == 7

@Suppress("UNCHECKED_CAST")
private fun <T> nothing(): T = null as T

class OwnFailure(message: String) : Exception(message)

/** Coroutines make a copy of an exception that went from one thread to another. */
fun failuresOfOtherThreads(): Boolean = listOf(OwnFailure("a"), IOException("a"), IllegalStateException("a")).all { thrown ->
    val caught = runCatching { runBlocking { withContext(Dispatchers.IO) { throw thrown } } }.exceptionOrNull()
    caught?.javaClass == thrown.javaClass && caught.message == "a"
}

/** Found by their companion, as the ones the compiler makes are. */
class Own(val text: String) {
    companion object {
        fun serializer(): KSerializer<String> = String.serializer()
    }
}

fun serializers(): Boolean = (serializer(Own::class.java) as KSerializer<*>).descriptor == String.serializer().descriptor &&
    Json.encodeToString(serializer<Map<String, List<Int>>>(), mapOf("a" to listOf(1))) == "{\"a\":[1]}"

data class Item(val name: String, val tags: List<String> = emptyList())

fun ownDataClass(): Boolean = ObjectMapper().registerKotlinModule().readValue<Item>("{\"name\":\"a\",\"tags\":[\"b\"]}") == Item("a", listOf("b"))

fun cacheInOwnFolder(): Boolean {
    val cache = Cache(File("cache"), 1000)
    return OkHttpClient.Builder().cache(cache).build().cache === cache && cache.size() == 0L
}

/** Members of libraries that take and give only what a plugin may name. */
fun librariesByReflection(): Boolean {
    val client = OkHttpClient()
    val builder = OkHttpClient::class.java.getMethod("newBuilder").invoke(client)
    val interceptors = OkHttpClient::class.java.getDeclaredField("interceptors").apply { isAccessible = true }.get(client) as List<*>
    val document = Class.forName("org.jsoup.Jsoup").getMethod("parse", String::class.java).invoke(null, "<p>a</p>")
    return builder is OkHttpClient.Builder && interceptors.size >= 0 && document.toString().contains("<p>a</p>")
}
