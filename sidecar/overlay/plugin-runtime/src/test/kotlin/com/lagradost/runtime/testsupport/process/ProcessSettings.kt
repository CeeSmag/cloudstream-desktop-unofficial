@file:JvmName("ProcessSettings")

package com.example.process

import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.io.PrintStream
import java.security.Provider
import java.security.Security
import java.util.Calendar
import java.util.Locale
import java.util.TimeZone
import java.util.function.ToIntFunction
import java.util.logging.Handler
import java.util.logging.Level
import java.util.logging.LogRecord
import java.util.logging.Logger
import javax.net.ssl.SSLContext

/**
 * A made-up plugin that changes settings of the whole process, looks whether they changed, and puts
 * them back. Each function answers `true` when nothing did.
 */
@Suppress("DEPRECATION")
private class OwnProvider : Provider("MadeUpForAll", 1.0, "made up")

private fun names() = Security.getProviders().map { it.name }

/** As Android plugins do it at their start; the answer is the JDK's for one that is there already. */
fun addedProvider(): Boolean = noProviderBy { Security.addProvider(OwnProvider()) }

fun firstProvider(): Boolean = noProviderBy { Security.insertProviderAt(OwnProvider(), 1) }

fun referredProvider(): Boolean = noProviderBy { ToIntFunction<Provider>(Security::addProvider).applyAsInt(OwnProvider()) }

private fun noProviderBy(add: () -> Int): Boolean {
    val before = names()
    val answer = add()
    val isLeft = names() == before
    Security.removeProvider("MadeUpForAll")
    return isLeft && answer == -1
}

fun removedProvider(): Boolean {
    val before = Security.getProviders()
    Security.removeProvider(before.last().name)
    val isLeft = names() == before.map { it.name }
    Security.addProvider(before.last())
    return isLeft
}

fun tlsDefault(): Boolean {
    val before = SSLContext.getDefault()
    SSLContext.setDefault(SSLContext.getInstance("TLS").apply { init(null, null, null) })
    return (SSLContext.getDefault() === before).also { SSLContext.setDefault(before) }
}

fun language(): Boolean {
    val before = Locale.getDefault(Locale.Category.FORMAT)
    Locale.setDefault(Locale("tr", "TR"))
    val isLeft = Locale.getDefault(Locale.Category.FORMAT) == before
    Locale.setDefault(Locale.Category.FORMAT, Locale("ar"))
    return (isLeft && Locale.getDefault(Locale.Category.FORMAT) == before).also { Locale.setDefault(before) }
}

fun timeZone(): Boolean {
    val before = Calendar.getInstance().timeZone
    TimeZone.setDefault(TimeZone.getTimeZone(if (before.id == "Asia/Tokyo") "UTC" else "Asia/Tokyo"))
    return (Calendar.getInstance().timeZone.id == before.id).also { TimeZone.setDefault(before) }
}

fun streams(): Boolean {
    val before = Triple(System.`in`, System.out, System.err)
    System.setIn(InputStream.nullInputStream())
    System.setOut(PrintStream(ByteArrayOutputStream()))
    System.setErr(PrintStream(ByteArrayOutputStream()))
    val isLeft = System.`in` === before.first && System.out === before.second && System.err === before.third
    System.setIn(before.first)
    System.setOut(before.second)
    System.setErr(before.third)
    return isLeft
}

private class Listener : Handler() {
    var heard = 0
    override fun publish(record: LogRecord) { heard++ }
    override fun flush() = Unit
    override fun close() = Unit
}

/** Whether a handler on the logger [name] hears nothing of what is logged below it. */
private fun isDeaf(name: String): Boolean {
    val listener = Listener()
    val logger = Logger.getLogger(name)
    logger.addHandler(listener)
    Logger.getLogger("$name.made.up".trimStart('.')).severe("made up")
    logger.removeHandler(listener)
    return listener.heard == 0
}

fun loggersOfOthers(): Boolean = listOf("", "com", "okhttp3", "okhttp3.OkHttpClient", "java").filterNot(::isDeaf).isEmpty()

fun levelsOfOthers(): Boolean {
    val logger = Logger.getLogger("okhttp3.internal")
    val before = logger.level
    logger.level = if (before == Level.SEVERE) Level.FINE else Level.SEVERE
    return (logger.level == before).also { logger.level = before }
}
