package sidecar

import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.insecureApp
import com.lagradost.cloudstream3.network.PageResolveBackend
import com.lagradost.cloudstream3.network.WebViewResolver
import com.lagradost.nicehttp.Requests
import com.lagradost.runtime.loader.stubs.CloudflareSolver
import com.lagradost.runtime.loader.stubs.PageResolve
import org.conscrypt.Conscrypt
import java.io.File
import java.security.Security
import java.util.Locale

/**
 * Turns on Cloudflare verification for every HTTP client plugins reach through `app`: the folder the
 * app watches for verification requests is `<data folder>/cloudflare`, and the challenge interceptor
 * is added to the shared clients. Without a data folder (tests) it does nothing.
 */
object CloudflareSetup {
    /**
     * Installs Conscrypt (BoringSSL) as the top JCA security provider before OkHttp initializes its
     * TLS `Platform`. Extracts its native library inside `<data>/conscrypt` so Windows AppContainer
     * and Linux Landlock workers have modify+execute rights without touching global temp dirs.
     * Falls back cleanly to stock JVM JSSE if Conscrypt cannot load on this platform.
     */
    fun installTlsProvider(): Boolean {
        if (Security.getProvider("Conscrypt") != null) return true
        val dataDir = System.getProperty("cloudstream.data.dir")
        if (!dataDir.isNullOrBlank() && System.getProperty("org.conscrypt.tmpdir").isNullOrBlank()) {
            val tmp = File(dataDir, "conscrypt")
            runCatching {
                tmp.mkdirs()
                // Sweep stale extracted native libraries left by earlier workers (Windows holds
                // loaded DLLs open past JVM shutdown hooks, so deleteOnExit cannot remove them).
                tmp.listFiles()?.forEach { stale -> runCatching { stale.delete() } }
                System.setProperty("org.conscrypt.tmpdir", tmp.absolutePath)
            }
        }
        return runCatching {
            withRootLocale { Security.insertProviderAt(Conscrypt.newProvider(), 1) }
            CloudflareSolver.log("INFO", "TLS provider: Conscrypt (BoringSSL)")
            true
        }.getOrElse { error ->
            CloudflareSolver.log("WARN", "Conscrypt TLS provider unavailable; falling back to JVM JSSE: ${error.javaClass.simpleName}: ${error.message}")
            false
        }
    }

    /**
     * Runs [block] with the default locale set to [Locale.ROOT], then puts the old one back.
     * Conscrypt names its native library from `os.name.toLowerCase()` with the default locale, and
     * under Turkish (`tr_TR`) "Linux" lowers to "lınux" (dotless ı): the library is never found and
     * every plugin falls back to JSSE, whose TLS Cloudflare refuses the verification cookies over.
     */
    internal fun <T> withRootLocale(block: () -> T): T {
        val previous = Locale.getDefault()
        Locale.setDefault(Locale.ROOT)
        try {
            return block()
        } finally {
            Locale.setDefault(previous)
        }
    }

    fun install() {
        // Always disable OkHttp 5 fastFallback on shared clients: Windows AppContainer strict
        // handle checks crash the JVM (0xc0000008) when Happy Eyeballs closes a racing socket
        // while another thread is inside sun.nio.ch.Net.pollConnect.
        disableFastFallback(app)
        runCatching { disableFastFallback(insecureApp) }
        val dataDir = System.getProperty("cloudstream.data.dir")
        if (dataDir.isNullOrBlank()) {
            CloudflareSolver.log("WARN", "no data folder: Cloudflare verification is off")
            return
        }
        val exchangeDir = File(dataDir, "cloudflare")
        CloudflareSolver.exchangeDir = exchangeDir
        WebViewResolver.installBackend(
            PageResolveBackend { spec, requestCallBack ->
                PageResolve.resolve(spec, exchangeDir, requestCallBack)
            },
        )
        addTo(app)
        runCatching { addTo(insecureApp) }
        CloudflareSolver.log("INFO", "verification is on; exchange folder ${CloudflareSolver.exchangeDir}; the app answers within ${CloudflareSolver.solveTimeoutMs / 1000}s at most")
    }

    private fun disableFastFallback(requests: Requests) {
        val client = requests.baseClient
        if (!client.fastFallback) return
        requests.baseClient = client.newBuilder().fastFallback(false).build()
    }

    private fun addTo(requests: Requests) {
        val client = requests.baseClient
        val hasInterceptor = client.interceptors.contains(CloudflareSolver.interceptor)
        val hasScope = client.networkInterceptors.contains(CloudflareSolver.clearanceScope)
        if (hasInterceptor && hasScope && !client.fastFallback) return
        val builder = client.newBuilder().fastFallback(false)
        if (!hasInterceptor) {
            builder.addInterceptor(CloudflareSolver.interceptor)
        }
        if (!hasScope) {
            builder.addNetworkInterceptor(CloudflareSolver.clearanceScope)
        }
        requests.baseClient = builder.build()
    }
}
