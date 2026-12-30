package com.lagradost.runtime.loader.stubs

import com.lagradost.runtime.library.LibraryGuards
import com.lagradost.runtime.loader.PluginTrust
import okhttp3.Dns
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Response
import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.Proxy
import java.net.ProxySelector
import java.net.SocketAddress
import java.net.URI
import java.net.URL
import java.net.URLConnection
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Network security gate for CloudStream plugins.
 *
 * Blocks `file://` and non-HTTP(S)/WS(S) schemes as well as SSRF / local-network connections
 * (loopback, localhost, RFC1918 private LAN, link-local / cloud metadata, CGNAT, and IPv6 ULA).
 */
object URLStub {
    private val ALLOWED_SCHEMES = setOf("http", "https", "ws", "wss", "socket")
    private val guardInstalled = AtomicBoolean(false)

    /** OkHttp's resolver for plugin clients: the shared [GuardedResolver]. */
    private object SafeDns : Dns {
        override fun lookup(hostname: String): List<InetAddress> = refusedAsFailure { GuardedResolver.SYSTEM.resolve(hostname) }
    }

    private object SafeInterceptor : Interceptor {
        override fun intercept(chain: Interceptor.Chain): Response = refusedAsFailure {
            val request = chain.request()
            val url = request.url
            validateScheme(url.scheme)
            validateHost(url.host)
            chain.proceed(request)
        }
    }

    /**
     * Gives a refusal to OkHttp as the failed connection it stands for. Anything but an [IOException] on
     * its threads makes it cancel the call, and of a cancelled call the library behind `app.get` never
     * tells the one who waits: the plugin's function hung until the app gave the plugin up.
     */
    internal inline fun <T> refusedAsFailure(act: () -> T): T = try {
        act()
    } catch (refused: SecurityException) {
        throw IOException(refused.message, refused)
    }

    @JvmStatic
    fun installNetworkGuard() {
        if (!guardInstalled.compareAndSet(false, true)) return
        val delegate = ProxySelector.getDefault()
        ProxySelector.setDefault(object : ProxySelector() {
            override fun select(uri: URI?): List<Proxy> {
                if (uri != null && !isJudgedAtTheConnection()) {
                    validateUri(uri)
                }
                return delegate?.select(uri) ?: listOf(Proxy.NO_PROXY)
            }

            override fun connectFailed(uri: URI?, sa: SocketAddress?, ioe: IOException?) {
                delegate?.connectFailed(uri, sa, ioe)
            }
        })
    }

    /**
     * OkHttp chooses the proxy in the middle of a call, where no refusal does: see [refusedAsFailure] for a
     * [SecurityException], and after an [IOException] here it chooses again, without end and until the
     * memory is full. Where it connects to is judged by `LibraryCallGuard.checkConnection`, which leaves
     * trusted plugins alone; they, and the JDK's own client, are still refused here.
     */
    private fun isJudgedAtTheConnection(): Boolean = LibraryGuards.isInstalled() && !PluginTrust.callerIsTrusted() &&
        StackWalker.getInstance().walk { frames -> frames.anyMatch { it.className == OKHTTP_ROUTES } }

    private const val OKHTTP_ROUTES = "okhttp3.internal.connection.RouteSelector"

    @JvmStatic
    fun buildSafeOkHttpClient(builder: OkHttpClient.Builder): OkHttpClient {
        if (!builder.interceptors().contains(SafeInterceptor)) {
            builder.addInterceptor(SafeInterceptor)
        }
        if (!builder.networkInterceptors().contains(SafeInterceptor)) {
            builder.addNetworkInterceptor(SafeInterceptor)
        }
        if (!builder.interceptors().contains(CloudflareSolver.interceptor)) {
            builder.addInterceptor(CloudflareSolver.interceptor)
        }
        if (!builder.networkInterceptors().contains(CloudflareSolver.clearanceScope)) {
            builder.addNetworkInterceptor(CloudflareSolver.clearanceScope)
        }
        builder.dns(SafeDns)
        // Windows AppContainer enforces strict handle checks; OkHttp 5's Happy Eyeballs
        // (FastFallbackExchangeFinder) closes losing TCP sockets while sun.nio.ch.Net.pollConnect
        // is active, raising fatal EXCEPTION_INVALID_HANDLE (0xc0000008) in WS2_32.dll/ntdll.dll.
        builder.fastFallback(false)
        return builder.build()
    }

    @JvmStatic
    fun validateUrl(url: URL) {
        validateScheme(url.protocol)
        val host = url.host
        if (host.isNullOrBlank()) {
            throw SecurityException("Plugin Security: URL with missing host is blocked!")
        }
        validateHost(host)
    }

    @JvmStatic
    fun validateUri(uri: URI) {
        val scheme = uri.scheme
        if (!scheme.isNullOrBlank()) {
            validateScheme(scheme)
        }
        val host = uri.host ?: uri.authority?.substringBeforeLast(':')
        if (!host.isNullOrBlank()) {
            validateHost(host)
        }
    }

    @JvmStatic
    fun validateScheme(scheme: String?) {
        val normalized = scheme?.lowercase()?.trim() ?: ""
        if (normalized == "file") {
            throw SecurityException("Plugin Security: file:// URLs are blocked!")
        }
        if (normalized !in ALLOWED_SCHEMES) {
            throw SecurityException("Plugin Security: Disallowed URL scheme '$normalized'!")
        }
    }

    @JvmStatic
    fun validateHost(host: String) {
        val normalized = validateHostName(host)
        val addresses = try {
            InetAddress.getAllByName(normalized)
        } catch (_: Throwable) {
            return
        }
        requirePublic(host, addresses.asList())
    }

    /** Refuses when one of the [addresses] of [host] is not on the internet. */
    internal fun requirePublic(host: String, addresses: List<InetAddress>) {
        val local = addresses.firstOrNull(::isPrivateOrLocalAddress) ?: return
        val refusal = "Plugin Security: Private/local network address '${local.hostAddress}' for '$host' is blocked!"
        // The one case ordinary users meet: say so, or it reads like a fault of the plugin.
        val isBlockedName = IpLiteral.parse(host) == null && (local.isAnyLocalAddress || local.isLoopbackAddress)
        throw SecurityException(if (isBlockedName) "$refusal A DNS blocker or the hosts file sends the site's name to this computer." else refusal)
    }

    /**
     * Refuses local host names without any lookup and returns the normalized name
     * (lower case, brackets and surrounding blanks removed).
     */
    @JvmStatic
    fun validateHostName(host: String): String {
        val normalized = host.trim().trimStart('[').trimEnd(']').lowercase()
        if (normalized.isEmpty() ||
            normalized == "localhost" ||
            normalized.endsWith(".localhost") ||
            normalized.endsWith(".local")
        ) {
            throw SecurityException("Plugin Security: Local network access to '$host' is blocked!")
        }
        return normalized
    }

    @JvmStatic
    fun isPrivateOrLocalAddress(addr: InetAddress): Boolean {
        if (addr.isLoopbackAddress ||
            addr.isAnyLocalAddress ||
            addr.isLinkLocalAddress ||
            addr.isSiteLocalAddress ||
            addr.isMulticastAddress
        ) {
            return true
        }
        val raw = addr.address
        if (raw.size == 4) {
            val b0 = raw[0].toInt() and 0xFF
            val b1 = raw[1].toInt() and 0xFF
            if (b0 == 0 || b0 == 10 || b0 == 127) return true
            if (b0 == 100 && b1 in 64..127) return true
            if (b0 == 169 && b1 == 254) return true
            if (b0 == 172 && b1 in 16..31) return true
            if (b0 == 192 && b1 == 168) return true
        } else if (raw.size == 16) {
            val b0 = raw[0].toInt() and 0xFF
            if ((b0 and 0xFE) == 0xFC) return true
        }
        return false
    }

    private val HTTP_ONLY_SCHEMES = setOf("http", "https")

    /** Shared SSRF-hardened OkHttp client used by [openConnection] / [openStream]. */
    private val safeHttpClient: OkHttpClient by lazy {
        buildSafeOkHttpClient(OkHttpClient.Builder())
    }

    @JvmStatic
    fun openConnection(url: URL): URLConnection {
        val scheme = validateHttpUrl(url)
        return if (scheme == "https") {
            SafeHttpsURLConnection(url, safeHttpClient)
        } else {
            SafeHttpURLConnection(url, safeHttpClient)
        }
    }

    @JvmStatic
    fun openConnection(url: URL, proxy: Proxy): URLConnection {
        if (proxy != Proxy.NO_PROXY) {
            throw SecurityException("Plugin Security: Custom proxy in URL.openConnection is blocked!")
        }
        return openConnection(url)
    }

    @JvmStatic
    fun openStream(url: URL): InputStream {
        return openConnection(url).getInputStream()
    }

    @JvmStatic
    fun getContent(url: URL): Any {
        return openConnection(url).getInputStream()
    }

    @JvmStatic
    fun getContent(url: URL, classes: Array<Class<*>>): Any? =
        selectContent(openConnection(url).getInputStream(), classes)

    internal fun selectContent(stream: InputStream, classes: Array<Class<*>>): Any? {
        if (classes.any { it.isAssignableFrom(InputStream::class.java) }) {
            return stream
        }
        stream.close()
        return null
    }

    private fun validateHttpUrl(url: URL): String {
        val scheme = url.protocol?.lowercase()?.trim() ?: ""
        if (scheme !in HTTP_ONLY_SCHEMES) {
            throw SecurityException("Plugin Security: Disallowed URL.openConnection scheme '$scheme'!")
        }
        validateUrl(url)
        return scheme
    }
}
