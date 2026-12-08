package com.lagradost.runtime.loader.stubs

import java.net.InetAddress
import java.net.UnknownHostException

/**
 * Replaces [java.net.InetSocketAddress] in plugin bytecode.
 *
 * Plugins that ship a local proxy helper name this class even when nothing calls the helper, and
 * the sandbox refused the whole plugin for it. The JDK class stays denied: its `(String, int)`
 * constructor looks the name up with the system resolver. Here an address is only data:
 * - A host name is resolved through [GuardedResolver] (via [InetAddressStub.Resolution]), which
 *   refuses local names and private answers; IP literals are parsed without a lookup. An unknown
 *   name gives an unresolved address, as the JDK does.
 * - No reverse lookup: [getHostName] is the given name or the address text.
 * - The socket stubs decide what an address may be used for: [ServerSocketStub] binds loopback
 *   only and [SocketStub] never connects out, so building an address grants no network access.
 *
 * Immutable, so instances are safe to share between threads.
 */
class InetSocketAddressStub private constructor(
    private val portNumber: Int,
    private val host: String?,
    private val resolved: InetAddress?,
) : SocketAddressStub() {

    /** The wildcard address and [port], as `new InetSocketAddress(port)`. */
    constructor(port: Int) : this(checkPort(port), null, wildcard())

    /** [address] (the wildcard when null) and [port]. */
    constructor(address: InetAddress?, port: Int) : this(checkPort(port), null, address ?: wildcard())

    /** [hostname] resolved through the guarded resolver; unresolved when the name is unknown. */
    constructor(hostname: String?, port: Int) :
        this(checkPort(port), requireHost(hostname), lookUp(requireHost(hostname), PRODUCTION))

    fun getPort(): Int = portNumber

    /** The resolved address, or null when unresolved. */
    fun getAddress(): InetAddress? = resolved

    /** The given host name, else the address text; never a reverse lookup. */
    fun getHostName(): String = host ?: resolved?.hostAddress.orEmpty()

    /** Same as [getHostName]: the name as given, without a lookup. */
    fun getHostString(): String = getHostName()

    fun isUnresolved(): Boolean = resolved == null

    override fun toString(): String = "${host.orEmpty()}/${resolved?.hostAddress ?: UNRESOLVED_TEXT}:$portNumber"

    override fun equals(other: Any?): Boolean {
        if (other !is InetSocketAddressStub || other.portNumber != portNumber) return false
        val mine = resolved
        val theirs = other.resolved
        if (mine != null || theirs != null) return mine == theirs
        return host.equals(other.host, ignoreCase = true)
    }

    override fun hashCode(): Int =
        (resolved?.hashCode() ?: host?.lowercase()?.hashCode() ?: 0) + portNumber

    companion object {
        private const val MAX_PORT = 0xFFFF
        private const val IPV4_BYTES = 4
        private const val UNRESOLVED_TEXT = "<unresolved>"
        private val PRODUCTION = InetAddressStub.Resolution(GuardedResolver.SYSTEM)

        /** An address for [host] and [port] with no lookup, as the JDK's `createUnresolved`. */
        @JvmStatic
        fun createUnresolved(host: String?, port: Int): InetSocketAddressStub =
            InetSocketAddressStub(checkPort(port), requireHost(host), null)

        /** Like the `(String, int)` constructor with an injected [resolution] (tests). */
        internal fun resolvedWith(
            hostname: String?,
            port: Int,
            resolution: InetAddressStub.Resolution,
        ): InetSocketAddressStub {
            val checkedPort = checkPort(port)
            val checkedHost = requireHost(hostname)
            return InetSocketAddressStub(checkedPort, checkedHost, lookUp(checkedHost, resolution))
        }

        private fun checkPort(port: Int): Int {
            require(port in 0..MAX_PORT) { "port out of range:$port" }
            return port
        }

        private fun requireHost(hostname: String?): String =
            requireNotNull(hostname) { "hostname can't be null" }

        /** Guarded lookup; refusals propagate, an unknown name is unresolved (JDK semantics). */
        private fun lookUp(hostname: String, resolution: InetAddressStub.Resolution): InetAddress? =
            try {
                resolution.getByName(hostname)
            } catch (_: UnknownHostException) {
                null
            }

        private fun wildcard(): InetAddress = InetAddress.getByAddress(ByteArray(IPV4_BYTES))
    }
}
