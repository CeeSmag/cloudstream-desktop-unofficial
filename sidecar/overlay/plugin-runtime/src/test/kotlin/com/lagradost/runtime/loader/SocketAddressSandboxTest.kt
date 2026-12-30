package com.lagradost.runtime.loader

import com.lagradost.runtime.loader.stubs.DatagramSocketStub
import com.lagradost.runtime.loader.stubs.ServerSocketStub
import com.lagradost.runtime.security.PluginSecurityVerifier
import com.lagradost.runtime.testsupport.SyntheticClass
import com.lagradost.runtime.testsupport.SyntheticJar
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.MethodVisitor
import org.objectweb.asm.Opcodes
import java.io.Closeable
import java.io.File
import java.lang.reflect.InvocationTargetException
import java.net.InetAddress
import java.net.Socket
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertTrue

/**
 * A plugin that builds socket addresses (a local proxy helper, say) loads untrusted and stays
 * contained: end to end through [PluginBytecodeTransformer] -> [PluginSecurityVerifier] ->
 * [CompatPluginClassLoader] over [SafePluginClassLoader]. It may listen on loopback only and still
 * cannot open an outbound socket.
 */
class SocketAddressSandboxTest {

    @TempDir
    lateinit var tempDir: File

    private val loaders = mutableListOf<CompatPluginClassLoader>()

    @AfterEach
    fun closeLoaders() {
        loaders.forEach { it.close() }
    }

    @Test
    fun `a plugin that names InetSocketAddress passes verification untrusted once transformed`() {
        val jar = SyntheticJar.write(tempDir, "proxy", proxyShaped())
        PluginBytecodeTransformer.transform(jar)

        PluginSecurityVerifier.verifyJar(jar, "proxy-plugin", isTrusted = false)

        val calls = SyntheticJar.calls(jar)
        assertFalse(calls.any { it.contains("java/net/InetSocketAddress") || it.contains("java/net/SocketAddress") }, calls.toString())
        assertTrue(calls.any { it.startsWith("$STUBS/InetSocketAddressStub.<init>") }, calls.toString())
    }

    @Test
    fun `the plugin listens on loopback and nowhere else`() {
        val proxy = transformedAndLoaded()

        listening(proxy, "127.0.0.1") { port -> assertTrue(port in 1..MAX_PORT, "bound to a loopback port: $port") }

        val lan = assertFailsWith<InvocationTargetException> { proxy.call("listenOn", "192.168.1.10") }
        assertIs<SecurityException>(lan.cause)
    }

    @Test
    fun `a wildcard bind stays on loopback`() {
        val proxy = transformedAndLoaded()
        listening(proxy, "0.0.0.0") { port -> Socket(InetAddress.getLoopbackAddress(), port).close() }
    }

    @Test
    fun `the plugin still cannot open an outbound socket`() {
        val proxy = transformedAndLoaded()
        val refused = assertFailsWith<InvocationTargetException> { proxy.call("connectOut") }
        assertIs<SecurityException>(refused.cause)
    }

    @Test
    fun `unresolved addresses are built without a lookup`() {
        val proxy = transformedAndLoaded()
        assertEquals(true, proxy.call("isUnresolved", "example.invalid"))
    }

    /** `use` and try-with-resources take the stand-in for the `Closeable` the JDK's type is. */
    @Test
    fun `sockets close themselves at the end of their use`() {
        assertTrue(Closeable::class.java.isAssignableFrom(DatagramSocketStub::class.java))
        val server = ServerSocketStub(0)
        val accepted = server.use { listening ->
            Socket(InetAddress.getLoopbackAddress(), listening.getLocalPort()).use { listening.accept() }
        }
        accepted.use { assertTrue(it.isConnected()) }

        assertTrue(server.isClosed() && accepted.isClosed())
    }

    private fun transformedAndLoaded(): Class<*> {
        val jar = SyntheticJar.write(tempDir, "proxy${loaders.size}", proxyShaped())
        PluginBytecodeTransformer.transform(jar)
        PluginSecurityVerifier.verifyJar(jar, "proxy-plugin", isTrusted = false)
        val parent = SafePluginClassLoader(this::class.java.classLoader, isTrusted = false)
        val loader = CompatPluginClassLoader(arrayOf(jar.toURI().toURL()), parent)
        loaders += loader
        return loader.loadClass(PROBE.replace('/', '.'))
    }

    /** Runs [check] with the port the plugin's `listenOn(host)` bound, then closes its server. */
    private fun listening(proxy: Class<*>, host: String, check: (Int) -> Unit) {
        val server = proxy.call("listenOn", host) as ServerSocketStub
        try {
            check(server.getLocalPort())
        } finally {
            server.close()
        }
    }

    private fun Class<*>.call(name: String, vararg args: Any?): Any? =
        methods.single { it.name == name }.invoke(null, *args)

    /** Shaped like a local SOCKS helper: `ServerSocket()` + `bind(InetSocketAddress)`, then `connect`. */
    private fun proxyShaped(): SyntheticClass = SyntheticClass(PROBE)
        .method("listenOn", "(Ljava/lang/String;)Ljava/lang/Object;") {
            newObject(SERVER_SOCKET)
            visitVarInsn(Opcodes.ASTORE, 1)
            visitVarInsn(Opcodes.ALOAD, 1)
            visitInsn(Opcodes.ICONST_1)
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, SERVER_SOCKET, "setReuseAddress", "(Z)V", false)
            visitVarInsn(Opcodes.ALOAD, 1)
            addressOf { visitVarInsn(Opcodes.ALOAD, 0) }
            visitIntInsn(Opcodes.BIPUSH, BACKLOG)
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, SERVER_SOCKET, "bind", "(L$SOCKET_ADDRESS;I)V", false)
            visitVarInsn(Opcodes.ALOAD, 1)
            visitInsn(Opcodes.ARETURN)
        }
        .method("connectOut", "()V") {
            newObject(SOCKET)
            visitLdcInsn("example.invalid")
            visitIntInsn(Opcodes.SIPUSH, HTTPS_PORT)
            visitMethodInsn(
                Opcodes.INVOKESTATIC,
                INET_SOCKET_ADDRESS,
                "createUnresolved",
                "(Ljava/lang/String;I)L$INET_SOCKET_ADDRESS;",
                false,
            )
            visitIntInsn(Opcodes.SIPUSH, CONNECT_TIMEOUT_MS)
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, SOCKET, "connect", "(L$SOCKET_ADDRESS;I)V", false)
            visitInsn(Opcodes.RETURN)
        }
        .method("isUnresolved", "(Ljava/lang/String;)Z") {
            visitVarInsn(Opcodes.ALOAD, 0)
            visitIntInsn(Opcodes.SIPUSH, HTTPS_PORT)
            visitMethodInsn(
                Opcodes.INVOKESTATIC,
                INET_SOCKET_ADDRESS,
                "createUnresolved",
                "(Ljava/lang/String;I)L$INET_SOCKET_ADDRESS;",
                false,
            )
            visitMethodInsn(Opcodes.INVOKEVIRTUAL, INET_SOCKET_ADDRESS, "isUnresolved", "()Z", false)
            visitInsn(Opcodes.IRETURN)
        }

    private fun MethodVisitor.newObject(type: String) {
        visitTypeInsn(Opcodes.NEW, type)
        visitInsn(Opcodes.DUP)
        visitMethodInsn(Opcodes.INVOKESPECIAL, type, "<init>", "()V", false)
    }

    /** `new InetSocketAddress(InetAddress.getByName(<host>), 0)`, host pushed by [pushHost]. */
    private fun MethodVisitor.addressOf(pushHost: MethodVisitor.() -> Unit) {
        visitTypeInsn(Opcodes.NEW, INET_SOCKET_ADDRESS)
        visitInsn(Opcodes.DUP)
        pushHost()
        visitMethodInsn(Opcodes.INVOKESTATIC, "java/net/InetAddress", "getByName", "(Ljava/lang/String;)Ljava/net/InetAddress;", false)
        visitInsn(Opcodes.ICONST_0)
        visitMethodInsn(Opcodes.INVOKESPECIAL, INET_SOCKET_ADDRESS, "<init>", "(Ljava/net/InetAddress;I)V", false)
    }

    private companion object {
        const val PROBE = "com/example/net/ExampleLocalProxy"
        const val STUBS = "com/lagradost/runtime/loader/stubs"
        const val SERVER_SOCKET = "java/net/ServerSocket"
        const val SOCKET = "java/net/Socket"
        const val SOCKET_ADDRESS = "java/net/SocketAddress"
        const val INET_SOCKET_ADDRESS = "java/net/InetSocketAddress"
        const val BACKLOG = 50
        const val HTTPS_PORT = 443
        const val CONNECT_TIMEOUT_MS = 3000
        const val MAX_PORT = 65535
    }
}
