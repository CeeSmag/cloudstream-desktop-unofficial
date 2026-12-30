@file:JvmName("HomeCalls")

package com.example.web

import com.lagradost.nicehttp.Requests
import kotlinx.coroutines.runBlocking
import okhttp3.Dns
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okhttp3.dnsoverhttps.DnsOverHttps
import java.net.InetAddress
import java.net.Proxy
import java.util.concurrent.CompletableFuture

/** A made-up plugin that calls a server on this computer with clients of every kind. */
@JvmField
var closedAddress: String = ""

private fun OkHttpClient.call(address: String = closedAddress): String = newCall(Request.Builder().url(address).build()).execute().use { it.body.string() }

fun plainClient(): Any? = OkHttpClient().call()

fun builtClient(): Any? = OkHttpClient.Builder().build().call()

fun renewedClient(): Any? = OkHttpClient().newBuilder().build().call()

fun referredClient(): Any? = (::OkHttpClient as () -> OkHttpClient)().call()

fun referredBuild(): Any? = OkHttpClient.Builder().let { it::build }().call()

class Own : OkHttpClient()

fun ownClient(): Any? = Own().call()

fun reflectedClient(): Any? = OkHttpClient::class.java.getConstructor().newInstance().call()

fun clientWithoutProxy(): Any? = OkHttpClient.Builder().proxy(Proxy.NO_PROXY).build().call()

fun clientWithoutInterceptors(): Any? = OkHttpClient.Builder().build().newBuilder().apply {
    interceptors().clear()
    networkInterceptors().clear()
}.build().call()

/** Made with the constructor, which leaves the resolver as it is; in Java it is an ordinary call. */
fun clientWithOwnNames(): Any? = OkHttpClient::class.java.getConstructor(OkHttpClient.Builder::class.java).newInstance(OkHttpClient.Builder().dns(object : Dns {
    override fun lookup(hostname: String): List<InetAddress> = listOf(InetAddress.getByName("127.0.0.1"))
})).call(closedAddress.replace("127.0.0.1", "example.test"))

fun libraryClient(): Any? = runBlocking { Requests().get(closedAddress).text }

fun libraryClientOfOwnClient(): Any? = runBlocking { Requests(OkHttpClient()).get(closedAddress).text }

fun namesOverHttps(): Any? = DnsOverHttps.Builder().client(OkHttpClient()).url(closedAddress.toHttpUrl()).build().lookup("example.test")

fun webSocket(): Any? {
    val end = CompletableFuture<String>()
    OkHttpClient().newWebSocket(Request.Builder().url(closedAddress).build(), object : WebSocketListener() {
        override fun onOpen(webSocket: WebSocket, response: Response) { end.complete("opened") }
        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            if (response == null) end.completeExceptionally(t) else end.complete("answered ${response.code}")
        }
    })
    return end.get(5, java.util.concurrent.TimeUnit.SECONDS)
}
