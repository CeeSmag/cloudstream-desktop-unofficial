package com.example.reflection.refused

import kotlin.coroutines.Continuation
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

/** Runs a suspend function that does not wait, without a coroutine library. */
internal fun <T> (suspend () -> T).startWith(done: (Result<T>) -> Unit) = startCoroutine(
    object : Continuation<T> {
        override val context: CoroutineContext = EmptyCoroutineContext
        override fun resumeWith(result: Result<T>) = done(result)
    },
)
