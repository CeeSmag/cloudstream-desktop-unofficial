package com.example.reflection.claims

import kotlin.jvm.internal.FunctionReferenceImpl
import kotlin.reflect.KFunction

// A made-up plugin; the test changes the metadata of `Claims` and `ClaimedFile.kt` so that they name classes of the JDK.

open class ClaimedBase

class Claims : ClaimedBase()

fun inheritedByClaim(): Any? =
    (FunctionReferenceImpl(1, Claims::class.java, "availableProcessors", "availableProcessors()I", 0) as KFunction<*>)
        .call(Runtime.getRuntime())

fun facadeByClaim(): Any? =
    (FunctionReferenceImpl(0, Class.forName("com.example.reflection.claims.ClaimedFileKt"), "lineSeparator", "lineSeparator()Ljava/lang/String;", 1) as KFunction<*>)
        .call()
