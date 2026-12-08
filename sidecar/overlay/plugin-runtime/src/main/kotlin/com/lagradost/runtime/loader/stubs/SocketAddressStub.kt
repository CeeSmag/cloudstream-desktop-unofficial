package com.lagradost.runtime.loader.stubs

/**
 * Replaces [java.net.SocketAddress] in plugin bytecode.
 *
 * The JDK type stays out of plugin reach ([com.lagradost.runtime.loader.SafePluginClassLoader]
 * refuses it, and the static verifier denies it), so remapped plugin code and the socket stubs
 * share this base type instead. [InetSocketAddressStub] is the only kind the stubs accept.
 */
abstract class SocketAddressStub
