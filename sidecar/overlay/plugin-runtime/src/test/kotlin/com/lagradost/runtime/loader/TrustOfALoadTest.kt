package com.lagradost.runtime.loader

import com.lagradost.runtime.testsupport.SyntheticClass
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File
import java.nio.file.Path
import java.util.UUID
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Whether a plugin is trusted is what the app says with the load, not what a list in the data folder says. */
class TrustOfALoadTest {

    @Test
    fun `a plugin in the stored list is not trusted by it`(@TempDir dir: Path) {
        val plugin = plugin(dir)
        ExtensionLoader.addTrusted(plugin)
        try {
            assertTrue(ExtensionLoader.isTrusted(plugin), "the list has it")
            assertFalse(ExtensionLoader.transpileOrVerify(plugin).isTrusted)
        } finally {
            ExtensionLoader.removeTrusted(plugin)
        }
    }

    @Test
    fun `a trusted load leaves no trust behind`(@TempDir dir: Path) {
        val plugin = plugin(dir)

        assertTrue(ExtensionLoader.transpileOrVerify(plugin, forceBypassSecurity = true).isTrusted)

        assertFalse(ExtensionLoader.isTrusted(plugin))
        assertFalse(ExtensionLoader.transpileOrVerify(plugin).isTrusted)
    }

    private fun plugin(dir: Path): File {
        val name = "Trust${UUID.randomUUID().toString().take(8)}"
        val file = File(dir.toFile(), "$name.cs3")
        ZipOutputStream(file.outputStream()).use { zip ->
            zip.putNextEntry(ZipEntry("manifest.json"))
            zip.write("""{"name":"$name","internalName":"$name","pluginClassName":"org.example.$name"}""".toByteArray())
            zip.putNextEntry(ZipEntry("org/example/$name.class"))
            zip.write(SyntheticClass("org/example/$name").bytes())
        }
        return file
    }
}
