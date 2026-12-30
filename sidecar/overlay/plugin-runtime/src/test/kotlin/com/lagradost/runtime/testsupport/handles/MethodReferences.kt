@file:JvmName("MethodReferences")

package com.example.handles

import okhttp3.OkHttpClient
import java.io.File
import java.io.InputStream
import java.net.InetAddress
import java.net.URL
import java.util.TimeZone
import java.util.concurrent.Callable
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.function.Function
import java.util.function.Supplier
import java.util.function.ToIntFunction

/** A made-up plugin with ordinary method references; the compiler makes a method handle of each. */

fun client(): OkHttpClient = Function<OkHttpClient.Builder, OkHttpClient>(OkHttpClient.Builder::build).apply(OkHttpClient.Builder())

fun clientOfBuilder(): OkHttpClient {
    val builder = OkHttpClient.Builder()
    return Supplier<OkHttpClient>(builder::build).get()
}

fun pool(): ExecutorService = Supplier<ExecutorService>(Executors::newCachedThreadPool).get()

fun poolOfSize(): ExecutorService = Function<Int, ExecutorService>(Executors::newFixedThreadPool).apply(64)

fun zone(): TimeZone = Supplier<TimeZone>(TimeZone::getDefault).get()

fun locale(): java.util.Locale = Supplier<java.util.Locale>(java.util.Locale::getDefault).get()

fun zoneId(): java.time.ZoneId = Supplier<java.time.ZoneId>(java.time.ZoneId::systemDefault).get()

fun processors(): Int = ToIntFunction<Runtime>(Runtime::availableProcessors).applyAsInt(Runtime.getRuntime())

fun variable(): String? = Function<String, String?>(System::getenv).apply("PATH")

fun openLocalFile(): InputStream = Function<URL, InputStream>(URL::openStream).apply(URL("file:///made-up.txt"))

fun lookUpLocalName(): InetAddress = Function<String, InetAddress>(InetAddress::getByName).apply("localhost")

fun fileOutside(): File = Function<String, File>(::File).apply("../../outside.txt")

fun fileInside(): File = Function<String, File>(::File).apply("inside.txt")

fun ownFunction(): String = Function<String, String>(::shout).apply("hello")

fun ownObject(): Int = Callable(listOf(1, 2, 3)::size).call()

private fun shout(text: String) = text.uppercase()
