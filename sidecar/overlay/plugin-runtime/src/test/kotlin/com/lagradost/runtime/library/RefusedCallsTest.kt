package com.lagradost.runtime.library

import com.lagradost.runtime.testsupport.GuardedWorld
import com.lagradost.runtime.testsupport.RefusedCalls
import com.sun.net.httpserver.HttpServer
import org.junit.jupiter.api.Test
import java.net.InetAddress
import java.net.InetSocketAddress
import java.util.concurrent.atomic.AtomicInteger
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * How a refused address ends: once per address, at once, and in a way whoever waits for the call hears
 * of. A [SecurityException] on OkHttp's thread made `app.get` wait for ever, and an exception while it
 * chooses a proxy makes OkHttp choose again until the memory is full.
 */
class RefusedCallsTest {

    @Test
    fun `each refused address is tried once`() = withServer { port ->
        for (isFast in listOf(false, true)) {
            assertEquals(listOf("127.0.0.1", refusal("127.0.0.1", "127.0.0.1")), run("triesOf", "http://127.0.0.1:$port/", isFast, port))
            assertEquals(
                listOf("10.0.0.1", "10.0.0.2", "192.168.1.1", refusal("10.0.0.1", "site.test")),
                run("tries", listOf("10.0.0.1", "10.0.0.2", "192.168.1.1"), isFast, port),
            )
        }
    }

    @Test
    fun `an address that is not local is still found behind a refused one`() = withServer { port ->
        for (isFast in listOf(false, true)) {
            assertEquals(listOf("10.0.0.1", "203.0.113.7", "hello"), run("tries", listOf("10.0.0.1", "203.0.113.7"), isFast, port))
        }
    }

    @Test
    fun `a site that sends the call on to this computer ends it with one more try`() = withServer { port ->
        for (isFast in listOf(false, true)) {
            assertEquals(listOf("203.0.113.7", "127.0.0.1", refusal("127.0.0.1", "127.0.0.1")), run("triesOf", "http://site.test/home", isFast, port))
        }
    }

    @Test
    fun `an answer of a DNS blocker is refused once and named for what it is`() = withServer { port ->
        val said = "IOException: Plugin Security: Private/local network address '0.0.0.0' for 'site.test' is blocked! " +
            "A DNS blocker or the hosts file sends the site's name to this computer."

        assertEquals(listOf("0.0.0.0", said), run("tries", listOf("0.0.0.0"), false, port))
        assertEquals(listOf("0.0.0.0", "0:0:0:0:0:0:0:0", said), run("tries", listOf("0.0.0.0", "::"), false, port))
    }

    /** Without the fix the library's calls answer "no answer", after the five seconds the test waits. */
    @Test
    fun `every way to call hears of the refusal`() {
        val answers = run("answersOf", "http://127.0.0.1:9/")

        assertEquals(6, answers.size)
        assertEquals(emptyList(), answers.filterNot { it.endsWith(refusal("127.0.0.1", "127.0.0.1")) })
    }

    @Test
    fun `the shared client also passes a refused proxy choice on`() {
        assertEquals("IOException: made up refusal", GuardedWorld.shared.call(OWNER, "answerToRefusedProxyChoice"))
    }

    @Suppress("UNCHECKED_CAST")
    private fun run(function: String, vararg arguments: Any): List<String> = GuardedWorld.shared.call(OWNER, function, *arguments) as List<String>

    private fun refusal(address: String, host: String) = "IOException: Plugin Security: Private/local network address '$address' for '$host' is blocked!"

    /** Answers "hello", and sends `/home` on to itself by the address of this computer; no refused call may arrive. */
    private fun withServer(use: (Int) -> Unit) {
        val server = HttpServer.create(InetSocketAddress(InetAddress.getLoopbackAddress(), 0), 0)
        val refusedCalls = AtomicInteger()
        server.createContext("/") { call ->
            if (call.requestHeaders.getFirst("Host")?.startsWith("site.test") != true) refusedCalls.incrementAndGet()
            if (call.requestURI.path == "/home") {
                call.responseHeaders.add("Location", "http://127.0.0.1:${server.address.port}/")
                call.sendResponseHeaders(302, -1)
            } else {
                call.sendResponseHeaders(200, 5)
                call.responseBody.use { it.write("hello".toByteArray()) }
            }
            call.close()
        }
        server.start()
        try {
            use(server.address.port)
        } finally {
            server.stop(0)
        }
        assertTrue(refusedCalls.get() == 0, "a refused call arrived")
    }

    private companion object {
        val OWNER: String = RefusedCalls::class.java.name
    }
}
