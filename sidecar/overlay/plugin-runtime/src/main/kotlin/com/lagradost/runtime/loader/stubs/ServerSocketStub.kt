package com.lagradost.runtime.loader.stubs

import java.io.Closeable
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.SocketException
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Replaces [java.net.ServerSocket] in plugin bytecode.
 *
 * Always binds to loopback with an ephemeral or requested port on 127.0.0.1 only —
 * never 0.0.0.0 / LAN. Enough for FlixProxy-style local header proxies; not enough
 * for a malicious LAN listener.
 *
 * `new ServerSocket()` is unbound, as in the JDK; [bind] then puts it on loopback (a wildcard or
 * missing address means loopback here, a LAN address is refused). One bind per socket: the claim
 * is atomic, so concurrent binds cannot both succeed. It is [Closeable] as the JDK's is, which `use`
 * and try-with-resources rely on.
 */
class ServerSocketStub : Closeable {
    private val server: ServerSocket
    private val bindClaimed: AtomicBoolean

    constructor(port: Int) {
        server = ServerSocket(port, DEFAULT_BACKLOG, InetAddress.getByName("127.0.0.1"))
        bindClaimed = AtomicBoolean(true)
    }

    /** Unbound, as `new ServerSocket()`. */
    constructor() {
        server = ServerSocket()
        bindClaimed = AtomicBoolean(false)
    }

    constructor(port: Int, backlog: Int) {
        server = ServerSocket(port, backlog, InetAddress.getByName("127.0.0.1"))
        bindClaimed = AtomicBoolean(true)
    }

    constructor(port: Int, backlog: Int, bindAddr: InetAddress?) {
        val loopback = InetAddress.getByName("127.0.0.1")
        if (bindAddr != null && !bindAddr.isLoopbackAddress) {
            throw SecurityException(
                "Plugin Security: Server sockets may only bind to loopback (127.0.0.1), not '${bindAddr.hostAddress}'.",
            )
        }
        server = ServerSocket(port, backlog, loopback)
        bindClaimed = AtomicBoolean(true)
    }

    /** Binds an unbound socket to [endpoint] with the JDK's default backlog. */
    fun bind(endpoint: SocketAddressStub?) {
        bind(endpoint, DEFAULT_BACKLOG)
    }

    /**
     * Binds an unbound socket to [endpoint] on loopback.
     *
     * @throws SecurityException for an address that is neither loopback nor the wildcard.
     * @throws SocketException when already bound or the address is unresolved.
     */
    fun bind(endpoint: SocketAddressStub?, backlog: Int) {
        val local = loopbackEndpoint(endpoint)
        if (!bindClaimed.compareAndSet(false, true)) throw SocketException("Already bound")
        try {
            server.bind(local, backlog)
        } catch (error: Throwable) {
            bindClaimed.set(false)
            throw error
        }
    }

    fun isBound(): Boolean = server.isBound

    fun setReuseAddress(on: Boolean) {
        server.reuseAddress = on
    }

    fun getReuseAddress(): Boolean = server.reuseAddress

    /** The bound port, or -1 while unbound (JDK semantics). */
    fun getLocalPort(): Int = server.localPort

    fun accept(): SocketStub = SocketStub.wrapAccepted(server.accept())

    override fun close() {
        server.close()
    }

    fun isClosed(): Boolean = server.isClosed

    private companion object {
        /** The JDK's backlog when none is given. */
        const val DEFAULT_BACKLOG = 50

        fun loopbackEndpoint(endpoint: SocketAddressStub?): InetSocketAddress {
            if (endpoint == null) return InetSocketAddress(InetAddress.getLoopbackAddress(), 0)
            if (endpoint !is InetSocketAddressStub) throw IllegalArgumentException("Unsupported address type")
            val address = endpoint.getAddress() ?: throw SocketException("Unresolved address")
            val local = when {
                address.isAnyLocalAddress -> InetAddress.getLoopbackAddress()
                address.isLoopbackAddress -> address
                else -> throw SecurityException(
                    "Plugin Security: Server sockets may only bind to loopback, not '${address.hostAddress}'.",
                )
            }
            return InetSocketAddress(local, endpoint.getPort())
        }
    }
}
