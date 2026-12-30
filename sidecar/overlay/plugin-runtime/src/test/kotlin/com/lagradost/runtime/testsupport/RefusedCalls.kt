package com.lagradost.runtime.testsupport

import com.lagradost.nicehttp.Requests
import com.lagradost.runtime.loader.PluginTrust
import com.lagradost.runtime.loader.stubs.CloudflareSolver
import com.lagradost.runtime.loader.stubs.URLStub
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.Call
import okhttp3.Callback
import okhttp3.Dns
import okhttp3.EventListener
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.ProxySelector
import java.net.Socket
import java.net.SocketAddress
import java.util.concurrent.CompletableFuture
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.TimeUnit
import javax.net.SocketFactory

/** What tests have HTTP clients do inside a [GuardedWorld] whose process has an untrusted plugin. */
object RefusedCalls {

    /**
     * Every address a client tries for `site.test`, which has these [addresses], and what the call gives.
     * [port] is where a connection that is let through ends, whatever its address: at the test's server.
     */
    fun tries(addresses: List<String>, isFast: Boolean, port: Int): List<String> = triesOf("http://site.test/", addresses, isFast, port)

    /** The same for an [address] that needs no name, or for one the server sends the call on to. */
    fun triesOf(address: String, isFast: Boolean, port: Int): List<String> = triesOf(address, listOf(PUBLIC), isFast, port)

    private fun triesOf(address: String, addresses: List<String>, isFast: Boolean, port: Int): List<String> {
        PluginTrust.noteUntrustedPlugin()
        val tried = CopyOnWriteArrayList<String>()
        val client = OkHttpClient.Builder().retryOnConnectionFailure(true).fastFallback(isFast).callTimeout(DEADLINE_S, TimeUnit.SECONDS)
            .dns(resolver(addresses)).socketFactory(EndingAt(port)).eventListener(object : EventListener() {
                override fun connectStart(call: Call, inetSocketAddress: InetSocketAddress, proxy: Proxy) {
                    tried += inetSocketAddress.address.hostAddress
                }
            }).build()
        return tried + outcomeOf { client.newCall(Request.Builder().url(address).build()).execute().use { it.body.string() } }
    }

    /** How each way to make a call from another thread hears of a refusal; "no answer" when it never does. */
    fun answersOf(address: String): List<String> {
        PluginTrust.noteUntrustedPlugin()
        val selector = ProxySelector.getDefault()
        URLStub.installNetworkGuard()
        try {
            val shared = OkHttpClient.Builder().addInterceptor(CloudflareSolver.interceptor).build()
            return listOf(
                "library, own client: " + answerOf(OkHttpClient(), address),
                "library, shared client: " + answerOf(shared, address),
                "library, shared client renewed: " + answerOf(shared.newBuilder().build(), address),
                "library, built client: " + answerOf(URLStub.buildSafeOkHttpClient(OkHttpClient.Builder()), address),
                "callback: " + callbackOf(OkHttpClient(), address),
                "web socket: " + webSocketOf(OkHttpClient(), address),
            )
        } finally {
            ProxySelector.setDefault(selector)
        }
    }

    /**
     * The app's shared client where refusals come from the proxy choice as a [SecurityException]: for a
     * trusted plugin, or without the guards inside the libraries. Only the interceptor can help there.
     */
    fun answerToRefusedProxyChoice(): String {
        val refusing = object : ProxySelector() {
            override fun select(uri: java.net.URI?): List<Proxy> = throw SecurityException("made up refusal")
            override fun connectFailed(uri: java.net.URI?, sa: SocketAddress?, ioe: IOException?) = Unit
        }
        return answerOf(OkHttpClient.Builder().addInterceptor(CloudflareSolver.interceptor).proxySelector(refusing).build(), "http://site.test/")
    }

    /** `app.get`, as far as the library behind it goes. */
    private fun answerOf(client: OkHttpClient, address: String): String = outcomeOf {
        runBlocking { withTimeoutOrNull(DEADLINE_S * 1000) { Requests(client).get(address).text } } ?: "no answer"
    }

    private fun callbackOf(client: OkHttpClient, address: String): String {
        val end = CompletableFuture<String>()
        client.newCall(Request.Builder().url(address).build()).enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) { end.complete(outcomeOf { throw e }) }
            override fun onResponse(call: Call, response: Response) { end.complete(response.use { it.body.string() }) }
        })
        return end.completeOnTimeout("no answer", DEADLINE_S, TimeUnit.SECONDS).get()
    }

    private fun webSocketOf(client: OkHttpClient, address: String): String {
        val end = CompletableFuture<String>()
        client.newWebSocket(Request.Builder().url(address).build(), object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) { end.complete("opened") }
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) { end.complete(outcomeOf { throw t }) }
        })
        return end.completeOnTimeout("no answer", DEADLINE_S, TimeUnit.SECONDS).get()
    }

    private fun outcomeOf(call: () -> String): String = try {
        call()
    } catch (failure: Throwable) {
        "${failure.javaClass.simpleName}: ${failure.message}"
    }

    private fun resolver(addresses: List<String>) = object : Dns {
        override fun lookup(hostname: String): List<InetAddress> =
            addresses.map { InetAddress.getByAddress(hostname, InetAddress.getByName(it).address) }
    }

    /** Sockets that connect to the test's server, so that a call to a public address needs no network. */
    private class EndingAt(private val door: Int) : SocketFactory() {
        override fun createSocket(): Socket = object : Socket() {
            override fun connect(endpoint: SocketAddress?, timeout: Int) =
                super.connect(InetSocketAddress(InetAddress.getLoopbackAddress(), door), timeout)
        }

        override fun createSocket(host: String?, port: Int): Socket = createSocket()
        override fun createSocket(host: String?, port: Int, localHost: InetAddress?, localPort: Int): Socket = createSocket()
        override fun createSocket(host: InetAddress?, port: Int): Socket = createSocket()
        override fun createSocket(address: InetAddress?, port: Int, localAddress: InetAddress?, localPort: Int): Socket = createSocket()
    }

    /** Of the addresses set aside for examples; nobody has it. */
    private const val PUBLIC = "203.0.113.7"
    private const val DEADLINE_S = 5L
}
