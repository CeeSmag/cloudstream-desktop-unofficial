package com.lagradost.runtime.loader.stubs

import org.junit.jupiter.api.Test
import java.net.InetAddress
import java.net.Socket
import java.net.SocketException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertTrue

/** [ServerSocketStub.bind] stays on loopback; [SocketStub.connect] never goes out. */
class SocketStubAddressTest {

    private val loopback = InetAddress.getLoopbackAddress()

    @Test
    fun `an unbound server socket binds once, on loopback`() {
        val server = ServerSocketStub()
        try {
            assertFalse(server.isBound())
            assertEquals(-1, server.getLocalPort())
            server.setReuseAddress(true)
            assertTrue(server.getReuseAddress())
            server.bind(InetSocketAddressStub(loopback, 0))
            assertTrue(server.isBound())
            assertTrue(server.getLocalPort() > 0)
            assertFailsWith<SocketException> { server.bind(InetSocketAddressStub(loopback, 0)) }
        } finally {
            server.close()
        }
    }

    @Test
    fun `no address and the wildcard bind loopback`() {
        for (endpoint in listOf(null, InetSocketAddressStub(0))) {
            val server = ServerSocketStub()
            try {
                server.bind(endpoint, 10)
                Socket(loopback, server.getLocalPort()).close()
            } finally {
                server.close()
            }
        }
    }

    @Test
    fun `a LAN or unresolved address is refused and the socket stays unbound`() {
        val server = ServerSocketStub()
        try {
            val lan = InetSocketAddressStub(InetAddress.getByAddress(byteArrayOf(-64, -88, 1, 10)), 0)
            assertFailsWith<SecurityException> { server.bind(lan) }
            assertFailsWith<SocketException> { server.bind(InetSocketAddressStub.createUnresolved("videos.example", 0)) }
            assertFalse(server.isBound())
            server.bind(null)
            assertTrue(server.isBound(), "a refused bind does not use up the socket")
        } finally {
            server.close()
        }
    }

    @Test
    fun `an accepted connection is usable and cannot connect out`() {
        val server = ServerSocketStub(0)
        try {
            Socket(loopback, server.getLocalPort()).use {
                val accepted = server.accept()
                try {
                    accepted.setTcpNoDelay(true)
                    accepted.setKeepAlive(true)
                    assertTrue(accepted.getTcpNoDelay())
                    assertTrue(accepted.getKeepAlive())
                    val peer = accepted.getRemoteSocketAddress()
                    assertIs<InetSocketAddressStub>(peer)
                    assertTrue(peer.getAddress()!!.isLoopbackAddress)
                    val out = InetSocketAddressStub(InetAddress.getByAddress(byteArrayOf(93, -72, -40, 34)), 443)
                    assertFailsWith<SecurityException> { accepted.connect(out) }
                    assertFailsWith<SecurityException> { accepted.connect(out, 3000) }
                } finally {
                    accepted.close()
                }
            }
        } finally {
            server.close()
        }
    }

    @Test
    fun `concurrent binds of one socket succeed exactly once`() {
        val pool = Executors.newFixedThreadPool(BINDERS)
        try {
            repeat(ROUNDS) { round ->
                val server = ServerSocketStub()
                val start = CountDownLatch(1)
                val done = CountDownLatch(BINDERS)
                val bound = AtomicInteger()
                val refused = AtomicInteger()
                repeat(BINDERS) {
                    pool.execute {
                        try {
                            start.await()
                            server.bind(InetSocketAddressStub(loopback, 0))
                            bound.incrementAndGet()
                        } catch (_: SocketException) {
                            refused.incrementAndGet()
                        } finally {
                            done.countDown()
                        }
                    }
                }
                start.countDown()
                assertTrue(done.await(JOIN_TIMEOUT_SECONDS, TimeUnit.SECONDS), "round $round finished")
                server.close()
                assertEquals(1, bound.get(), "round $round")
                assertEquals(BINDERS - 1, refused.get(), "round $round")
            }
        } finally {
            pool.shutdownNow()
        }
    }

    private companion object {
        const val BINDERS = 8
        const val ROUNDS = 200
        const val JOIN_TIMEOUT_SECONDS = 10L
    }
}
