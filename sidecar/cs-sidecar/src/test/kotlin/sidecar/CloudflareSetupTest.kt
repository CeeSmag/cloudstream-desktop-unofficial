package sidecar

import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.insecureApp
import com.lagradost.runtime.loader.stubs.CloudflareSolver
import okhttp3.OkHttpClient
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.PrintStream
import java.nio.file.Files
import java.security.Security
import java.util.Locale
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Covers CloudflareSetup TLS provider installation, stale-DLL sweep, and shared-client wiring. */
class CloudflareSetupTest {
    private val originalDataDir = System.getProperty("cloudstream.data.dir")
    private val originalConscryptTmp = System.getProperty("org.conscrypt.tmpdir")
    private val originalAppClient = app.baseClient
    private val originalInsecureClient = insecureApp.baseClient

    @AfterTest
    fun restore() {
        restoreProperty("cloudstream.data.dir", originalDataDir)
        restoreProperty("org.conscrypt.tmpdir", originalConscryptTmp)
        app.baseClient = originalAppClient
        insecureApp.baseClient = originalInsecureClient
        CloudflareSolver.exchangeDir = null
        CloudflareSolver.reset()
    }

    private fun restoreProperty(key: String, value: String?) {
        if (value == null) System.clearProperty(key) else System.setProperty(key, value)
    }

    private fun captureErr(block: () -> Unit): String {
        val original = System.err
        val buffer = ByteArrayOutputStream()
        System.setErr(PrintStream(buffer, true, "UTF-8"))
        return try {
            block()
            buffer.toString("UTF-8")
        } finally {
            System.setErr(original)
        }
    }

    @Test
    fun `installTlsProvider prepares conscrypt tmpdir, sweeps stale files, installs Conscrypt, and is idempotent`() {
        val dir = Files.createTempDirectory("cs-setup-tls-").toFile()
        try {
            val conscryptDir = File(dir, "conscrypt").apply { mkdirs() }
            val stale = File(conscryptDir, "stale-old.dll").apply { writeText("old") }
            System.setProperty("cloudstream.data.dir", dir.absolutePath)
            System.clearProperty("org.conscrypt.tmpdir")
            Security.removeProvider("Conscrypt")

            val firstLog = captureErr {
                assertTrue(CloudflareSetup.installTlsProvider())
            }
            assertFalse(stale.exists(), "stale native library in conscrypt tmpdir must be swept")
            assertEquals(conscryptDir.absolutePath, System.getProperty("org.conscrypt.tmpdir"))
            assertEquals("Conscrypt", Security.getProviders().first().name)
            assertTrue(firstLog.contains("TLS provider: Conscrypt (BoringSSL)"), firstLog)

            // Second call returns true immediately without duplicating or logging again.
            val secondLog = captureErr {
                assertTrue(CloudflareSetup.installTlsProvider())
            }
            assertEquals("", secondLog)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `withRootLocale names libraries the same under Turkish and puts the locale back`() {
        val original = Locale.getDefault()
        val turkish = Locale.forLanguageTag("tr-TR")
        try {
            Locale.setDefault(turkish)
            // The bug: Conscrypt lowers the OS name with the default locale, and under tr the
            // capital I becomes a dotless ı ("conscrypt_openjdk_jni-lınux-x86_64" in the log).
            assertEquals("lınux", "LINUX".lowercase(Locale.getDefault()))

            val inside = CloudflareSetup.withRootLocale { "LINUX".lowercase(Locale.getDefault()) }
            assertEquals("linux", inside)
            assertEquals(turkish, Locale.getDefault(), "the viewer's locale is restored")

            assertFailsWith<IllegalStateException> {
                CloudflareSetup.withRootLocale { error("load failed") }
            }
            assertEquals(turkish, Locale.getDefault(), "restored even when loading throws")
        } finally {
            Locale.setDefault(original)
        }
    }

    @Test
    fun `install disables fastFallback and warns when no data dir is configured`() {
        System.clearProperty("cloudstream.data.dir")
        CloudflareSolver.exchangeDir = null
        app.baseClient = OkHttpClient.Builder().fastFallback(true).build()
        insecureApp.baseClient = OkHttpClient.Builder().fastFallback(true).build()

        val log = captureErr { CloudflareSetup.install() }
        assertFalse(app.baseClient.fastFallback)
        assertFalse(insecureApp.baseClient.fastFallback)
        assertNull(CloudflareSolver.exchangeDir)
        assertTrue(log.contains("no data folder: Cloudflare verification is off"), log)
    }

    @Test
    fun `install wires CloudflareSolver interceptors and exchangeDir on shared clients idempotently`() {
        val dir = Files.createTempDirectory("cs-setup-install-").toFile()
        try {
            System.setProperty("cloudstream.data.dir", dir.absolutePath)
            app.baseClient = OkHttpClient.Builder().fastFallback(true).build()
            insecureApp.baseClient = OkHttpClient.Builder().fastFallback(true).build()

            val log = captureErr { CloudflareSetup.install() }
            assertEquals(File(dir, "cloudflare"), CloudflareSolver.exchangeDir)
            assertFalse(app.baseClient.fastFallback)
            assertFalse(insecureApp.baseClient.fastFallback)
            assertTrue(CloudflareSolver.interceptor in app.baseClient.interceptors)
            assertTrue(CloudflareSolver.clearanceScope in app.baseClient.networkInterceptors)
            assertTrue(CloudflareSolver.interceptor in insecureApp.baseClient.interceptors)
            assertTrue(CloudflareSolver.clearanceScope in insecureApp.baseClient.networkInterceptors)
            assertTrue(log.contains("verification is on"), log)

            // Repeating install does not duplicate interceptors.
            val beforeClient = app.baseClient
            CloudflareSetup.install()
            assertEquals(1, app.baseClient.interceptors.count { it == CloudflareSolver.interceptor })
            assertEquals(1, app.baseClient.networkInterceptors.count { it == CloudflareSolver.clearanceScope })
            assertEquals(beforeClient, app.baseClient)
        } finally {
            dir.deleteRecursively()
        }
    }
}
