package sidecar

import com.fasterxml.jackson.databind.JsonNode
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.FutureTask
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadFactory
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.locks.Lock
import java.util.concurrent.locks.ReentrantReadWriteLock

/** Calls of one plugin JVM that run at the same time (a details page, a link search and its polls…). */
internal const val MAX_RUNNING_CALLS = 16

/** Calls waiting for a free thread; one more is answered `Busy` at once instead of waiting. */
internal const val MAX_WAITING_CALLS = 64

/** How long an idle call thread is kept before it ends. */
private const val IDLE_THREAD_SECONDS = 30L

/** The method that asks to give up a running call: `{"id": <the call's id>}`. */
internal const val CANCEL_METHOD = "cancel_call"

/** Error type of a call refused because every thread and waiting place is taken. */
internal const val BUSY_ERROR = "Busy"

/** Error type of a call the app gave up on (`cancel_call`). */
internal const val CANCELLED_ERROR = "Cancelled"

/**
 * Methods that change which plugins are loaded or what they read: they wait for the calls in
 * progress and run alone, as every call did when the sidecar answered one at a time.
 */
internal val EXCLUSIVE_METHODS = setOf("load_extension", "unload_extension", "plugin_settings", "save_plugin_settings")

/** Methods that never wait for an exclusive one: they touch no plugin, and the app uses `ping` to see whether we are stuck. */
internal val UNLOCKED_METHODS = setOf("ping", "set_debug_logging")

/** One request read from the app. */
internal data class Request(val id: JsonNode?, val method: String, val params: JsonNode)

/** Answers one request; throwing answers it with that error. */
internal fun interface RequestHandler {
    fun handle(request: Request): Any?
}

/** How many calls run and wait; tests make them small. */
internal data class CallLimits(val running: Int = MAX_RUNNING_CALLS, val waiting: Int = MAX_WAITING_CALLS)

/**
 * Runs the app's requests side by side and answers each of them exactly once, one whole line at a
 * time. Replies go out in the order calls finish; the app matches them by id.
 *
 * Before, one slow call (a plugin waiting 60 s for a site) held back every other call of the
 * plugin, so a stream's requests could never run next to that plugin's link search.
 */
internal class CallRunner(
    private val handler: RequestHandler,
    private val writeLine: (String) -> Unit,
    limits: CallLimits = CallLimits(),
) {
    private val executor = ThreadPoolExecutor(
        limits.running, limits.running, IDLE_THREAD_SECONDS, TimeUnit.SECONDS,
        ArrayBlockingQueue(limits.waiting), CallThreads(),
    ).apply { allowCoreThreadTimeOut(true) }

    /** Fair, so an exclusive call is not starved by a stream of shared ones. */
    private val plugins = ReentrantReadWriteLock(true)
    private val inFlight = ConcurrentHashMap<String, Call>()
    private val writing = Any()

    /** Takes one line of the app's input. Never throws: a bad line is answered with an error. */
    fun accept(line: String) {
        val request = try {
            parseRequest(line)
        } catch (failure: Exception) {
            SidecarLog.error("unreadable request: $failure", failure)
            write(errorReply(null, encodeError(failure)))
            return
        }
        if (request.method == CANCEL_METHOD) {
            cancel(request.params["id"])
            write(resultReply(request.id, null))
        } else {
            start(Call(request))
        }
    }

    /** Gives up the call `id`: it is answered `Cancelled` now and its thread is interrupted. */
    fun cancel(id: JsonNode?) {
        val call = inFlight.remove(keyOf(id)) ?: return
        SidecarLog.debug { "cancel id=$id method=${call.request.method}" }
        call.answer(errorReply(id, mapOf("type" to CANCELLED_ERROR, "message" to "the app gave up on this call")))
        call.task.cancel(true)
    }

    /** Calls started and not answered yet. */
    fun running(): Int = inFlight.size

    private fun start(call: Call) {
        val key = keyOf(call.request.id)
        if (inFlight.putIfAbsent(key, call) != null) {
            call.answer(errorReply(call.request.id, mapOf("type" to "DuplicateId", "message" to "id $key is in use")))
            return
        }
        try {
            executor.execute(call.task)
        } catch (refused: RejectedExecutionException) {
            inFlight.remove(key, call)
            SidecarLog.info("busy: refused id=${call.request.id} method=${call.request.method}")
            call.answer(errorReply(call.request.id, mapOf("type" to BUSY_ERROR, "message" to "too many calls at once")))
        }
    }

    private fun run(call: Call): Map<String, Any?> {
        val request = call.request
        val startedAt = System.nanoTime()
        SidecarLog.debug { "request id=${request.id} method=${request.method} params=${loggedParams(request.method, request.params)}" }
        val reply = try {
            val result = withPluginLock(request.method) { handler.handle(request) }
            SidecarLog.debug { "reply id=${request.id} method=${request.method} ok after ${elapsedMillis(startedAt)} ms" }
            resultReply(request.id, result)
        } catch (failure: Throwable) {
            if (!call.answered.get()) {
                SidecarLog.error("request id=${request.id} method=${request.method} failed after ${elapsedMillis(startedAt)} ms: $failure", failure)
            }
            errorReply(request.id, encodeError(failure))
        }
        inFlight.remove(keyOf(request.id), call)
        call.answer(reply)
        return reply
    }

    private fun <T> withPluginLock(method: String, work: () -> T): T {
        val lock: Lock = when (method) {
            in UNLOCKED_METHODS -> return work()
            in EXCLUSIVE_METHODS -> plugins.writeLock()
            else -> plugins.readLock()
        }
        lock.lockInterruptibly()
        try {
            return work()
        } finally {
            lock.unlock()
        }
    }

    /** Writes one reply as one line; a result Jackson cannot write is answered as an error instead. */
    private fun write(reply: Map<String, Any?>) {
        val text = try {
            replyMapper.writeValueAsString(reply)
        } catch (failure: Exception) {
            SidecarLog.error("reply id=${reply["id"]} could not be written: $failure", failure)
            replyMapper.writeValueAsString(errorReply(reply["id"], encodeError(failure)))
        }
        synchronized(writing) { writeLine(text) }
    }

    /** A request on its way: its task and whether it was answered (by its end or by a cancel). */
    private inner class Call(val request: Request) {
        val answered = AtomicBoolean(false)
        val task = FutureTask { run(this) }

        fun answer(reply: Map<String, Any?>) {
            if (answered.compareAndSet(false, true)) write(reply)
        }
    }
}

/** Names call threads so a thread dump shows which are ours; daemon so they never keep the JVM up. */
private class CallThreads : ThreadFactory {
    private val count = AtomicInteger()

    override fun newThread(work: Runnable): Thread =
        Thread(work, "sidecar-call-${count.incrementAndGet()}").apply { isDaemon = true }
}

internal fun parseRequest(line: String): Request {
    val node = replyMapper.readTree(line) ?: throw IllegalArgumentException("empty request")
    val method = node["method"]?.asText() ?: throw IllegalArgumentException("request without a method")
    return Request(node["id"], method, node["params"] ?: replyMapper.createObjectNode())
}

/** Ids are compared as JSON text, so `7` and `"7"` stay apart, as the app sends them. */
private fun keyOf(id: JsonNode?): String = id?.toString() ?: "null"

private fun resultReply(id: JsonNode?, result: Any?): Map<String, Any?> = mapOf("id" to id, "result" to result)

private fun errorReply(id: Any?, error: Map<String, Any?>): Map<String, Any?> = mapOf("id" to id, "error" to error)

private fun elapsedMillis(startedAt: Long) = (System.nanoTime() - startedAt) / 1_000_000
