package sidecar

import com.lagradost.common.platform.PlatformPaths
import com.lagradost.runtime.loader.PluginConversions
import java.io.File
import java.util.UUID
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.io.path.createTempDirectory
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** When the sidecar asks the app to start it afresh: after a costly conversion, and never once it holds a plugin. */
class ConvertFirstTest {
    private val appData = createTempDirectory("convert-first").toFile()
    private val plugin = File(appData, "extensions").apply { mkdirs() }.resolve("Made${UUID.randomUUID().toString().take(8)}.cs3")
    private val dataBefore: String? = System.setProperty("cloudstream.data.dir", File(appData, "sidecar").apply { mkdirs() }.path)

    init {
        PlatformPaths.pluginCacheDir.mkdirs() // Settled once for the whole test process, by whichever test comes first.
        ZipOutputStream(plugin.outputStream()).use { zip ->
            zip.putNextEntry(ZipEntry("manifest.json"))
            zip.write("""{"name":"Made","internalName":"Made","pluginClassName":"org.example.Missing"}""".toByteArray())
            zip.putNextEntry(ZipEntry("org/example/Other.class"))
            zip.write(checkNotNull(javaClass.getResourceAsStream("ConvertFirstTest\$Other.class")).use { it.readBytes() })
        }
    }

    private class Other

    @AfterTest
    fun cleanUp() {
        if (dataBefore == null) System.clearProperty("cloudstream.data.dir") else System.setProperty("cloudstream.data.dir", dataBefore)
        appData.deleteRecursively()
    }

    @Test
    fun `a costly conversion is said once, for the process after it finds it done`() {
        assertTrue(service(grownHeapMiB = 0).convertsAtACost(plugin.path, trusted = true))

        assertTrue(PluginConversions.isDone(plugin))
        assertFalse(service(grownHeapMiB = 0).convertsAtACost(plugin.path, trusted = true))
    }

    @Test
    fun `a small conversion stays in this process`() =
        assertFalse(service(grownHeapMiB = Long.MAX_VALUE).convertsAtACost(plugin.path, trusted = true))

    @Test
    fun `a process that has loaded something is not given up`() {
        val service = service(grownHeapMiB = 0)
        assertFailsWith<ClassNotFoundException> { service.loadExtension(plugin.path, trusted = true) }
        plugin.appendBytes(byteArrayOf(0)) // An update: to be converted again.

        assertFalse(service.convertsAtACost(plugin.path, trusted = true))
    }

    @Test
    fun `without the guards an untrusted plugin is not even converted`() {
        assertFailsWith<SecurityException> { ProviderService().convertsAtACost(plugin.path, trusted = false) }
        assertFalse(PluginConversions.isDone(plugin))
    }

    private fun service(grownHeapMiB: Long) = ProviderService(requireGuards = {}, grownHeapMiB)
}
