package com.lagradost.runtime.library

import com.lagradost.runtime.testsupport.GuardedWorld
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** No client a plugin can get hold of reaches this computer; the server here is a real one. */
class ConnectionGuardTest {

    @TempDir
    lateinit var tempDir: File

    @Test
    fun `no client of a plugin reaches this computer`() = Server().use { server ->
        assertEquals(emptyList(), GuardedWorld.shared.plugins("callsTo", tempDir, server.address, WEB, FILE, false))
        assertEquals(0, server.calls.get())
    }

    /**
     * The plain client connects, so what stops the untrusted plugin is the guard and not the server.
     * OkHttp connects on threads of its own, and there "trusted" means that this process never had an
     * untrusted plugin (the sidecar has one plugin each), so the test takes a world of its own.
     */
    @Test
    fun `trusted plugins are held only by the guard of built clients, as before`() = Server().use { server ->
        val lines = GuardedWorld().use { it.plugins("callsTo", tempDir, server.address, WEB, FILE, true) }
        val answers = lines.associate { it.substringBefore(": ") to it.substringAfter(": ") }

        assertEquals("hello", answers["plainClient"])
        assertEquals("hello", answers["ownClient"])
        assertTrue(answers.getValue("builtClient").contains("Plugin Security"), answers["builtClient"])
        assertTrue(server.calls.get() >= 2)
    }

    /** Answers every request with "hello". */
    private class Server : AutoCloseable {
        private val socket = ServerSocket(0, 50, InetAddress.getLoopbackAddress())
        val calls = AtomicInteger()
        val address = "http://127.0.0.1:${socket.localPort}/"

        init {
            thread(isDaemon = true) {
                while (!socket.isClosed) runCatching { socket.accept().use(::answer) }
            }
        }

        private fun answer(caller: java.net.Socket) {
            calls.incrementAndGet()
            val lines = caller.getInputStream().bufferedReader()
            while (!lines.readLine().isNullOrEmpty()) Unit
            caller.getOutputStream().write("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello".toByteArray())
        }

        override fun close() = socket.close()
    }

    private companion object {
        const val WEB = "com.example.web"
        const val FILE = "HomeCalls"
    }
}
