package sidecar

import com.example.guards.ProbePlugin
import com.fasterxml.jackson.databind.JsonNode
import com.lagradost.runtime.library.LibraryPacker
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.file.FileSystems
import java.nio.file.Files
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.concurrent.thread
import kotlin.io.path.createTempDirectory
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

/**
 * The guards inside the shared libraries in the real program: packed as the build packs it, started as
 * the app starts it, in a process of its own, and asked to load a plugin whose providers say what the
 * plugin got.
 */
class GuardedSidecarTest {
    private val appData = createTempDirectory("guarded-sidecar").toFile()
    private val data = File(appData, "sidecar").apply { mkdirs() }
    private val hosts = File(appData, "hosts.txt")
    private val plugin = File(appData, "extensions").apply { mkdirs() }.resolve("Probe.cs3").also(::writePlugin)

    @AfterTest
    fun cleanUp() {
        appData.deleteRecursively()
    }

    @Test
    fun `an untrusted plugin gets no further through a script than by itself`() =
        assertEquals(listOf("ordinary: 1+2", "closed: refused", NO_REQUESTS, "members handed to libraries: refused"), providersOf(load(packed, isTrusted = false)))

    @Test
    fun `a trusted plugin has scripts as before`() =
        assertEquals(listOf("ordinary: 1+2", "closed: true", NO_REQUESTS, "members handed to libraries: called"), providersOf(load(packed, isTrusted = true)))

    /** The libraries as they come, which is how the program would run if the build had not packed them. */
    @Test
    fun `without the guards only trusted plugins load`() {
        assertRefused(load(unpacked, isTrusted = false), "the libraries were not packed with guards")
        assertEquals(listOf("ordinary: 1+2", "closed: true", NO_REQUESTS, "members handed to libraries: called"), providersOf(load(unpacked, isTrusted = true)))
    }

    @Test
    fun `a changed, swapped, added or missing library lets no untrusted plugin in`() {
        val lib = File(appData, "lib")
        val (main, ui) = packed.map { File(lib, it.name) }
        val before = File(lib, "a-library.jar")
        fun assertNoticed(reasonInTheLog: String, change: () -> List<File>) {
            packed.first().parentFile.copyRecursively(lib, overwrite = true)
            assertRefused(load(change(), isTrusted = false), reasonInTheLog)
        }

        assertNoticed("[main.jar] is not as it was built") { listOf(main, ui).also { putUnguardedClass(main) } }
        assertNoticed("[ui.jar] is not as it was built") { listOf(main, ui).also { unpacked.first { it.extension == "jar" }.copyTo(ui, overwrite = true) } }
        assertNoticed("the libraries are [a-library.jar, main.jar, ui.jar]") { listOf(before, main, ui).also { putUnguardedClass(before) } }
        assertNoticed("the libraries are [main.jar] and should be [main.jar, ui.jar]") { listOf(main) }
    }

    /** One of the guarded classes as its library has it. */
    private fun putUnguardedClass(jar: File) = FileSystems.newFileSystem(jar.toPath(), mapOf("create" to "true")).use {
        val place = it.getPath("org/mozilla/javascript/MemberBox.class")
        Files.createDirectories(place.parent)
        Files.write(place, checkNotNull(javaClass.classLoader.getResourceAsStream("$place")).use { type -> type.readBytes() })
    }

    private fun assertRefused(reply: JsonNode, reasonInTheLog: String) {
        assertEquals("SecurityException", reply["error"]["type"].asText())
        assertTrue(reply["error"]["message"].asText().contains("guards inside the shared libraries are not in place"))
        assertTrue(File(appData, "log.txt").readText().contains(reasonInTheLog))
    }

    /**
     * The server is a real one on this computer; no client of the plugin may reach it. Each must hear of
     * the refusal: `app.get` used to wait for ever, and answers "no answer" here when it does so again.
     */
    @Test
    fun `no client of an untrusted plugin reaches this computer`() = ServerSocket(0, 50, InetAddress.getLoopbackAddress()).use { server ->
        val calls = AtomicInteger()
        thread(isDaemon = true) {
            while (!server.isClosed) runCatching { server.accept().use { calls.incrementAndGet() } }
        }

        assertEquals(CLIENTS.map { "$it: refused" }, outcomesOf("http://127.0.0.1:${server.localPort}/", isTrusted = false))
        assertEquals(0, calls.get(), "somebody called")
    }

    /**
     * Many networks answer for unwanted sites with 0.0.0.0. The sidecar finds it in a hosts file of the
     * test's own; the refusal must reach the plugin at once, and the app in words that name the reason.
     */
    @Test
    fun `a site that a DNS blocker answers for is refused at once and by name`() {
        hosts.writeText("0.0.0.0 blocked.example.test\n")
        val address = "http://blocked.example.test/"
        assertEquals(CLIENTS.map { "$it: refused" }, outcomesOf(address, isTrusted = false))

        val load = call("load", "provider" to "ordinary: 1+2", "url" to address)
        val said = ask(packed, call("load_extension", "path" to plugin.absolutePath, "trusted" to false), load).last()["error"]["message"].asText()
        assertTrue("address '0.0.0.0' for 'blocked.example.test' is blocked!" in said && "DNS blocker" in said, said)
    }

    /** A client without the app's interceptors is refused in the choice of its proxy, where nobody can tell the library. */
    @Test
    fun `the app's clients tell a trusted plugin of a refusal as well`() {
        val outcomes = outcomesOf("http://127.0.0.1:9/", isTrusted = true)
        assertEquals(listOf("app client: refused", "app client renewed: refused"), outcomes.filter { it.startsWith("app client") })
    }

    private fun outcomesOf(address: String, isTrusted: Boolean): List<String> {
        val search = call("search", "provider" to "ordinary: 1+2", "query" to address, "page" to 1)
        val found = ask(packed, call("load_extension", "path" to plugin.absolutePath, "trusted" to isTrusted), search).last()
        return checkNotNull(found["result"]) { "no answer but $found" }.findValuesAsText("name")
    }

    @Test
    fun `the service asks for the guards before it touches an untrusted plugin`() {
        val before = System.getProperty("cloudstream.data.dir")
        System.setProperty("cloudstream.data.dir", data.absolutePath)
        try {
            assertFailsWith<SecurityException> { ProviderService().loadExtension(plugin.absolutePath, trusted = false) }
        } finally {
            if (before == null) System.clearProperty("cloudstream.data.dir") else System.setProperty("cloudstream.data.dir", before)
        }
    }

    private fun providersOf(reply: JsonNode): List<String> =
        checkNotNull(reply["result"]) { "no answer but $reply" }.map { it["name"].asText() }

    private fun load(classPath: List<File>, isTrusted: Boolean): JsonNode =
        ask(classPath, call("load_extension", "path" to plugin.absolutePath, "trusted" to isTrusted)).single()

    private fun call(method: String, vararg parameters: Pair<String, Any>) = mapOf("id" to 1, "method" to method, "params" to mapOf(*parameters))

    /** Starts the sidecar and gives its answers to [calls], made one after the other. */
    private fun ask(classPath: List<File>, vararg calls: Map<String, Any>): List<JsonNode> {
        val java = File(System.getProperty("java.home"), "bin/java").path
        val names = if (hosts.exists()) arrayOf("-Djdk.net.hosts.file=${hosts.absolutePath}") else emptyArray()
        val process = ProcessBuilder(
            java, *names, "-Xmx512m", "-Djava.awt.headless=true", "-Dcloudstream.data.dir=${data.absolutePath}",
            "-Djava.util.prefs.PreferencesFactory=sidecar.NoOpPreferencesFactory",
            "-cp", classPath.joinToString(File.pathSeparator), "sidecar.SidecarMainKt",
        ).redirectError(File(appData, "log.txt")).start()
        try {
            val requests = process.outputStream.bufferedWriter()
            val replies = process.inputStream.bufferedReader()
            return calls.map { call ->
                requests.write(replyMapper.writeValueAsString(call) + "\n")
                requests.flush()
                replyMapper.readTree(replies.readLine() ?: error(File(appData, "log.txt").readText().takeLast(LOG_TAIL)))
            }
        } finally {
            process.outputStream.close() // The sidecar ends with its input.
            if (!process.waitFor(EXIT_SECONDS, TimeUnit.SECONDS)) process.destroyForcibly().waitFor()
        }
    }

    private fun writePlugin(file: File) = ZipOutputStream(file.outputStream()).use { zip ->
        fun add(name: String, content: ByteArray) {
            zip.putNextEntry(ZipEntry(name))
            zip.write(content)
            zip.closeEntry()
        }
        add("manifest.json", """{"name":"Probe","internalName":"Probe","version":1,"pluginClassName":"${ProbePlugin::class.java.name}"}""".toByteArray())
        val folder = ProbePlugin::class.java.packageName.replace('.', '/')
        val classes = File(ProbePlugin::class.java.protectionDomain.codeSource.location.toURI()).resolve(folder).listFiles().orEmpty()
        for (type in classes) add("$folder/${type.name}", type.readBytes())
    }

    private companion object {
        /** Every client the made-up plugin calls with. */
        val CLIENTS = listOf("jsoup", "own client", "client without proxy", "app client", "app client renewed", "own client in the library")

        /** Read from the standard input, a plugin could take the app's requests, or feed it its own with another stream. */
        const val NO_REQUESTS = "requests of the app: none"
        const val EXIT_SECONDS = 20L
        const val LOG_TAIL = 2000

        val unpacked = System.getProperty("java.class.path").split(File.pathSeparator).map(::File).filter(File::exists)

        /** Packed once for all tests here, without the tests themselves. */
        val packed: List<File> by lazy {
            val home = createTempDirectory("packed-sidecar").toFile()
            Runtime.getRuntime().addShutdownHook(Thread { home.deleteRecursively() })
            val tests = File(GuardedSidecarTest::class.java.protectionDomain.codeSource.location.toURI())
            assertEquals(emptySet(), LibraryPacker.pack(unpacked - tests, home))
            listOf("main.jar", "ui.jar").map { File(home, "lib/$it") }
        }
    }
}
