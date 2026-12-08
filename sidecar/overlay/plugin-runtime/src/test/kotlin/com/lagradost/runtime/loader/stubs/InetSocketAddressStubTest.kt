package com.lagradost.runtime.loader.stubs

import okhttp3.Dns
import org.junit.jupiter.api.Test
import java.net.InetAddress
import java.net.UnknownHostException
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** A resolver double for socket addresses: answers from a table and records every lookup. */
private class AddressTableDns(private val answers: Map<String, String>) : Dns {
    val lookups = mutableListOf<String>()

    override fun lookup(hostname: String): List<InetAddress> {
        lookups += hostname
        val ip = answers[hostname] ?: throw UnknownHostException(hostname)
        return listOf(InetAddress.getByAddress(hostname, InetAddress.getByName(ip).address))
    }
}

class InetSocketAddressStubTest {

    private val dns = AddressTableDns(mapOf("videos.example" to "93.184.216.34", "intranet.example" to "10.0.0.7"))
    private val resolution = InetAddressStub.Resolution(GuardedResolver(dns))

    @Test
    fun `a public name resolves through the guard`() {
        val address = InetSocketAddressStub.resolvedWith("videos.example", 443, resolution)
        assertEquals("93.184.216.34", address.getAddress()?.hostAddress)
        assertEquals("videos.example", address.getHostName())
        assertEquals(443, address.getPort())
        assertFalse(address.isUnresolved())
    }

    @Test
    fun `a name with a private answer is refused`() {
        assertFailsWith<SecurityException> { InetSocketAddressStub.resolvedWith("intranet.example", 80, resolution) }
    }

    @Test
    fun `a local name is refused before any lookup`() {
        assertFailsWith<SecurityException> { InetSocketAddressStub.resolvedWith("localhost", 80, resolution) }
        assertEquals(emptyList(), dns.lookups)
    }

    @Test
    fun `an unknown name is unresolved, as in the JDK`() {
        val address = InetSocketAddressStub.resolvedWith("missing.example", 80, resolution)
        assertTrue(address.isUnresolved())
        assertNull(address.getAddress())
    }

    @Test
    fun `IP literals are parsed without a lookup`() {
        val address = InetSocketAddressStub.resolvedWith("127.0.0.1", 8080, resolution)
        assertTrue(address.getAddress()!!.isLoopbackAddress)
        assertEquals(emptyList(), dns.lookups)
    }

    @Test
    fun `createUnresolved never looks up`() {
        val address = InetSocketAddressStub.createUnresolved("videos.example", 443)
        assertTrue(address.isUnresolved())
        assertEquals("videos.example", address.getHostString())
        assertEquals(emptyList(), dns.lookups)
    }

    @Test
    fun `port only and null address mean the wildcard`() {
        assertTrue(InetSocketAddressStub(8080).getAddress()!!.isAnyLocalAddress)
        assertTrue(InetSocketAddressStub(null as InetAddress?, 8080).getAddress()!!.isAnyLocalAddress)
    }

    @Test
    fun `host names are never looked up in reverse`() {
        val address = InetSocketAddressStub(InetAddress.getByAddress(byteArrayOf(93, -72, -40, 34)), 443)
        assertEquals("93.184.216.34", address.getHostName())
    }

    @Test
    fun `ports outside 0 to 65535 and a missing host are refused`() {
        for (port in listOf(-1, 65536)) {
            assertFailsWith<IllegalArgumentException> { InetSocketAddressStub(port) }
            assertFailsWith<IllegalArgumentException> { InetSocketAddressStub.createUnresolved("videos.example", port) }
        }
        assertFailsWith<IllegalArgumentException> { InetSocketAddressStub.createUnresolved(null, 80) }
        assertEquals(65535, InetSocketAddressStub(65535).getPort())
    }

    @Test
    fun `equality follows the address when resolved and the name when not`() {
        val loopback = InetAddress.getLoopbackAddress()
        assertEquals(InetSocketAddressStub(loopback, 80), InetSocketAddressStub(loopback, 80))
        assertEquals(InetSocketAddressStub(loopback, 80).hashCode(), InetSocketAddressStub(loopback, 80).hashCode())
        assertNotEquals(InetSocketAddressStub(loopback, 80), InetSocketAddressStub(loopback, 81))
        assertEquals(
            InetSocketAddressStub.createUnresolved("Videos.Example", 80),
            InetSocketAddressStub.createUnresolved("videos.example", 80),
        )
        assertEquals(
            InetSocketAddressStub.createUnresolved("Videos.Example", 80).hashCode(),
            InetSocketAddressStub.createUnresolved("videos.example", 80).hashCode(),
        )
        assertNotEquals(InetSocketAddressStub.createUnresolved("videos.example", 80), InetSocketAddressStub(loopback, 80))
    }
}
