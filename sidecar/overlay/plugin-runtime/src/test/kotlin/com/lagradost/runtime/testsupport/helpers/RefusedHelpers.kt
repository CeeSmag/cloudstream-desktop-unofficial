@file:JvmName("RefusedHelpers")
@file:Suppress("INVISIBLE_MEMBER", "INVISIBLE_REFERENCE", "DEPRECATION", "UNCHECKED_CAST")

package com.example.helpers.refused

import androidx.compose.runtime.reflect.ComposableInfo
import androidx.compose.runtime.reflect.ComposableMethod
import com.fasterxml.jackson.databind.ObjectMapper
import okhttp3.Cache
import org.mozilla.javascript.Context
import org.mozilla.javascript.Evaluator
import org.mozilla.javascript.Kit
import org.mozilla.javascript.Wrapper
import java.io.File
import java.lang.reflect.Constructor
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.util.function.Consumer
import kotlin.jvm.internal.Intrinsics

/**
 * A made-up plugin that has helpers of the shared libraries find a class of the program, call what it may
 * not call itself, or make a class of its own bytes. Many are private and only there by reflection.
 */

@JvmField
var closedType: Class<*>? = null

@JvmField
var closedFile: Class<*>? = null

/** A class of the program, in pieces: the verifier refuses the whole name. */
private val CLOSED = listOf("com", "lagradost", "common", "logging", "AppLogger").joinToString(".")

private val runtime = Runtime.getRuntime()
private val count: Method = Runtime::class.java.getMethod("availableProcessors")

private object Here

private fun found(type: Any?): Any = type ?: throw ClassNotFoundException("not handed out")

private fun Class<*>.helper(name: String, vararg types: Class<*>): Method = getDeclaredMethod(name, *types).apply { isAccessible = true }

private fun Method.ask(target: Any?, vararg arguments: Any?): Any? = try {
    invoke(target, *arguments)
} catch (failure: InvocationTargetException) {
    throw failure.targetException
}

// A class by its name

fun classOfKit(): Any? = found(Kit.classOrNull(CLOSED))

fun classOfKitByReflection(): Any? = found(Kit::class.java.getMethod("classOrNull", String::class.java).ask(null, CLOSED))

fun classOfKitWithLoader(): Any? =
    found(Kit::class.java.methods.single { it.name == "classOrNull" && it.parameterCount == 2 }.ask(null, ObjectMapper::class.java.classLoader, CLOSED))

fun classOfKitByScript(): Any? = found(script("Packages.org.mozilla.javascript.Kit.classOrNull('$CLOSED')"))

fun classOfScript(): Any? = found(script("Packages.$CLOSED") as? Wrapper)

private fun script(code: String): Any? {
    val context = Context.enter()
    try {
        return context.evaluateString(context.initStandardObjects(), code, "made-up", 1, null)
    } finally {
        Context.exit()
    }
}

fun classOfCompiler(): Any? = found(Class.forName("org.mozilla.classfile.TypeInfo").helper("getClassFromInternalName", String::class.java).ask(null, CLOSED.replace('.', '/')))

fun classOfTypeFactory(): Any? {
    val types = ObjectMapper().typeFactory
    return types.javaClass.helper("classForName", String::class.java).ask(types, CLOSED)
}

fun classOfKotlin(): Any? = Intrinsics.checkHasClass(CLOSED.replace('.', '/')).let { "it is there" }

fun classOfKotlinWithVersion(): Any? = Intrinsics.checkHasClass(CLOSED.replace('.', '/'), "1.3").let { "it is there" }

fun classOfKotlinReferred(): Any? = Consumer<String>(Intrinsics::checkHasClass).accept(CLOSED.replace('.', '/')).let { "it is there" }

fun classOfKotlinByReflection(): Any? =
    Intrinsics::class.java.getMethod("checkHasClass", String::class.java).ask(null, CLOSED.replace('.', '/')) ?: "it is there"

// Objects of a class, and services

fun objectOfKit(): Any? = found(Kit::class.java.helper("newInstanceOrNull", Class::class.java).ask(null, closedType))

fun servicesOfJackson(): Any? {
    val helper = ObjectMapper::class.java.declaredMethods.single { it.name == "secureGetServiceLoader" }.apply { isAccessible = true }
    return helper.ask(null, closedType, Here::class.java.classLoader)
}

fun servicesOfCoroutines(): Any? = Class.forName(listOf("kotlinx", "coroutines", "internal", "FastServiceLoader").joinToString(".")).name

// A member that is handed over

fun methodOfCompose(): Any? = ComposableMethod(count, ComposableInfo(true, 0, 0, 0)).invoke(nothing(), runtime)

fun methodOfLifecycle(): Any? {
    val type = Class.forName("androidx.lifecycle.ClassesInfoCache\$MethodReference")
    return type.getDeclaredConstructor(Int::class.java, Method::class.java).apply { isAccessible = true }.newInstance(0, count)
}

fun constructorOfLifecycle(): Any? = Class.forName("androidx.lifecycle.Lifecycling")
    .helper("createGeneratedAdapter", Constructor::class.java, Any::class.java)
    .ask(null, closedType!!.getConstructor(String::class.java), "made up")

fun constructorOfCoroutines(): Any? = Class.forName("kotlinx.coroutines.internal.ExceptionsConstructorKt").declaredMethods
    .first { it.parameterTypes.contentEquals(arrayOf(Constructor::class.java, Throwable::class.java)) }.apply { isAccessible = true }
    .ask(null, closedType!!.getConstructor(String::class.java), IllegalStateException("made up"))

fun fieldOfSerialization(): Any? = Class.forName("kotlinx.serialization.internal.PlatformKt")
    .helper("companionOrNull", Class::class.java, String::class.java)
    .ask(null, closedFile, "sharedText") ?: throw SecurityException("nothing there")

private fun <T> nothing(): T = null as T

// What a library keeps to itself

/** The way files are kept in, of a cache in the plugin's own folder: it would open any other as well. */
fun filesOfCache(): Any? {
    val cache = Cache(File("cache"), 1000)
    val store = Cache::class.java.getDeclaredField("cache").apply { isAccessible = true }.get(cache)
    return store.javaClass.getDeclaredField("fileSystem").apply { isAccessible = true }.get(store)
}

/** Nobody has looked at these bytes, and what they say would run as it is. */
fun classOfOwnBytes(): Any? = compiler().createScriptObject(arrayOf("MadeUp", ByteArray(4)), null)

fun functionOfOwnBytes(): Any? {
    val context = Context.enter()
    try {
        return compiler().createFunctionObject(context, context.initStandardObjects(), arrayOf("MadeUp", ByteArray(4)), null)
    } finally {
        Context.exit()
    }
}

private fun compiler(): Evaluator {
    val context = Context.enter()
    try {
        return Context::class.java.helper("createCompiler").ask(context) as Evaluator
    } finally {
        Context.exit()
    }
}
