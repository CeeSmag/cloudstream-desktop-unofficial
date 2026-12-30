package sidecar

import com.example.guards.Answer
import com.example.guards.ProbePlugin
import java.io.File
import java.util.concurrent.TimeUnit
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.io.path.createTempDirectory
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

/**
 * The guards inside the shared libraries in the real program: started as the app starts it, in a
 * process of its own, and asked to load a plugin whose providers say what the plugin got.
 */
class GuardedSidecarTest {
    private val appData = createTempDirectory("guarded-sidecar").toFile()
    private val data = File(appData, "sidecar").apply { mkdirs() }
    private val plugin = File(appData, "extensions").apply { mkdirs() }.resolve("Probe.cs3").also(::writePlugin)

    @AfterTest
    fun cleanUp() {
        appData.deleteRecursively()
    }

    @Test
    fun `an untrusted plugin gets no further through a script than by itself`() =
        assertEquals(listOf("ordinary: 1+2", "closed: refused"), providersOf(load("sidecar.SidecarMainKt", isTrusted = false)))

    @Test
    fun `a trusted plugin has scripts as before`() =
        assertEquals(listOf("ordinary: 1+2", "closed: true"), providersOf(load("sidecar.SidecarMainKt", isTrusted = true)))

    /** `serve` without the guarded loader is what is left when the guards cannot be set. */
    @Test
    fun `without the guards only trusted plugins load`() {
        val refusal = load(UnguardedSidecar::class.java.name, isTrusted = false)

        assertEquals("SecurityException", refusal["error"]["type"].asText())
        assertTrue(refusal["error"]["message"].asText().contains("guards inside the shared libraries are not in place"))
        assertEquals(listOf("ordinary: 1+2", "closed: true"), providersOf(load(UnguardedSidecar::class.java.name, isTrusted = true)))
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

    private fun providersOf(reply: com.fasterxml.jackson.databind.JsonNode): List<String> =
        checkNotNull(reply["result"]) { "no answer but $reply" }.map { it["name"].asText() }

    private fun load(mainClass: String, isTrusted: Boolean): com.fasterxml.jackson.databind.JsonNode {
        val java = File(System.getProperty("java.home"), "bin/java").path
        val process = ProcessBuilder(
            java, "-Xmx512m", "-Djava.awt.headless=true", "-Dcloudstream.data.dir=${data.absolutePath}",
            "-Djava.util.prefs.PreferencesFactory=sidecar.NoOpPreferencesFactory",
            "-cp", System.getProperty("java.class.path"), mainClass,
        ).redirectError(File(appData, "log.txt")).start()
        try {
            val request = mapOf("id" to 1, "method" to "load_extension", "params" to mapOf("path" to plugin.absolutePath, "trusted" to isTrusted))
            process.outputStream.bufferedWriter().run {
                write(replyMapper.writeValueAsString(request) + "\n")
                flush()
            }
            val reply = process.inputStream.bufferedReader().readLine() ?: error(File(appData, "log.txt").readText().takeLast(LOG_TAIL))
            return replyMapper.readTree(reply)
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
        for (type in listOf(ProbePlugin::class.java, Answer::class.java)) {
            val path = type.name.replace('.', '/') + ".class"
            add(path, checkNotNull(type.classLoader.getResourceAsStream(path)).use { it.readBytes() })
        }
    }

    private companion object {
        const val EXIT_SECONDS = 20L
        const val LOG_TAIL = 2000
    }
}

object UnguardedSidecar {
    @JvmStatic
    fun main(arguments: Array<String>) = serve()
}
