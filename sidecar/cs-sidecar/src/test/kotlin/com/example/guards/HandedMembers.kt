@file:Suppress("INVISIBLE_MEMBER", "INVISIBLE_REFERENCE", "UNCHECKED_CAST")

package com.example.guards

import androidx.compose.runtime.reflect.ComposableInfo
import androidx.compose.runtime.reflect.ComposableMethod
import androidx.compose.ui.platform.UriHandler
import java.lang.reflect.Constructor
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method

/** Hands helpers of Compose and its lifecycle library a member the plugin may not call itself. */
internal object HandedMembers {

    private val runtime = Runtime.getRuntime()
    private val count: Method = Runtime::class.java.getMethod("availableProcessors")

    /** "called" or "refused" when all ways agree, otherwise what each gave. */
    fun outcome(): String {
        val outcomes = listOf(::byCompose, ::byLifecycle, ::byAdapter).map { way -> runCatching(way).fold({ "called" }, ::saidBy) }.toSet()
        // Where nothing is refused this would start a program of the PC.
        val all = if (outcomes == setOf("refused")) outcomes + runCatching(::openAddress).fold({ "opened" }, ::saidBy) else outcomes
        return all.singleOrNull() ?: outcomes.toString()
    }

    private fun byCompose() = ComposableMethod(count, ComposableInfo(true, 0, 0, 0)).invoke(nothing(), runtime)

    private fun byLifecycle() = Class.forName("androidx.lifecycle.ClassesInfoCache\$MethodReference")
        .getDeclaredConstructor(Int::class.java, Method::class.java).apply { isAccessible = true }.newInstance(0, count)

    /** What it makes is no adapter; that it was made is enough here. */
    private fun byAdapter() = Class.forName("androidx.lifecycle.Lifecycling")
        .getDeclaredMethod("createGeneratedAdapter", Constructor::class.java, Any::class.java).apply { isAccessible = true }
        .let { runCatching { it.invoke(it.declaringClass.getField("INSTANCE").get(null), StringBuilder::class.java.getConstructor(String::class.java), "made up") } }
        .onFailure { if (it !is InvocationTargetException && it !is ClassCastException) throw it }

    private fun openAddress() {
        val maker = Class.forName("androidx.compose.ui.platform.PlatformUriHandler_desktopKt").getMethod("createPlatformUriHandler")
        (maker.invoke(null) as UriHandler).openUri("made-up-by-a-test:nothing")
    }

    private fun saidBy(failure: Throwable) =
        if (generateSequence(failure) { it.cause }.any { it is SecurityException }) "refused" else failure.toString()

    private fun <T> nothing(): T = null as T
}
