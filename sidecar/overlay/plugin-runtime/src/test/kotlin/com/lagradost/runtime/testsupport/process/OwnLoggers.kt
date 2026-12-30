@file:JvmName("OwnLoggers")

package com.example.process.own

import java.util.logging.Handler
import java.util.logging.Level
import java.util.logging.LogRecord
import java.util.logging.Logger

/** A made-up plugin that logs with loggers of its own name, which are its own affair. */
private class Listener : Handler() {
    val heard = mutableListOf<String>()
    override fun publish(record: LogRecord) { heard += record.message }
    override fun flush() = Unit
    override fun close() = Unit
}

private fun hears(logger: Logger): Boolean {
    val listener = Listener()
    logger.useParentHandlers = false
    logger.level = Level.INFO
    logger.addHandler(listener)
    logger.fine("quiet")
    logger.info("loud")
    val isThere = logger.handlers.toList() == listOf(listener)
    logger.removeHandler(listener)
    return isThere && listener.heard == listOf("loud") && logger.handlers.isEmpty()
}

fun named(): Boolean = hears(Logger.getLogger("ExampleTube"))

fun namedAfterItsClass(): Boolean = hears(Logger.getLogger("org.example.tube.Provider"))

fun anonymous(): Boolean = hears(Logger.getAnonymousLogger())

fun below(): Boolean = Logger.getLogger("ExampleTube.net").apply { parent = Logger.getLogger("ExampleTube") }.parent.name == "ExampleTube"
