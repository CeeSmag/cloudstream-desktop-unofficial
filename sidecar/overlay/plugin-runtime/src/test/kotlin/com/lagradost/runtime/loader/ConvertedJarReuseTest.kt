package com.lagradost.runtime.loader

import com.lagradost.common.platform.PlatformPaths
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import org.objectweb.asm.ClassWriter
import org.objectweb.asm.Opcodes
import java.io.File
import java.nio.file.FileSystems
import java.nio.file.Files
import java.nio.file.Path
import java.util.UUID
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

/**
 * A plugin update that is refused puts the previous file back with its old modification time.
 * The loader must then load the previous version's own bytes, not the jar it converted from the
 * refused version (which is newer on disk, so a time comparison picks it).
 */
class ConvertedJarReuseTest {

    @Test
    fun `restored older plugin is not served from the newer version's converted jar`(@TempDir dir: Path) {
        val name = uniqueName()
        val plugin = File(dir.toFile(), "$name.cs3")
        val oldTime = System.currentTimeMillis() - ONE_DAY_MS

        writePlugin(plugin, name, "v1")
        plugin.setLastModified(oldTime)
        assertEquals("v1", loadedVersion(plugin, name))

        // A fresh download is newer than any jar converted before it.
        writePlugin(plugin, name, "v2")
        plugin.setLastModified(System.currentTimeMillis() + ONE_HOUR_MS)
        assertEquals("v2", loadedVersion(plugin, name))

        writePlugin(plugin, name, "v1")
        plugin.setLastModified(oldTime)
        assertEquals("v1", loadedVersion(plugin, name), "the restored version's own bytes are loaded")
    }

    /** They convert plugins and store settings, and used to leave both in the folders of whoever ran them. */
    @Test
    fun `tests keep their data in a folder of their own`() {
        val home = checkNotNull(System.getProperty("tests.home")) { "the build file sets it, with the folders that follow from it" }
        assertTrue(PlatformPaths.appDataDir.startsWith(home), "${PlatformPaths.appDataDir}")
    }

    @Test
    fun `unchanged plugin reuses its converted jar`(@TempDir dir: Path) {
        val name = uniqueName()
        val plugin = File(dir.toFile(), "$name.cs3")
        writePlugin(plugin, name, "v1")

        val first = ExtensionLoader.transpileOrVerify(plugin).jarToLoad
        val firstWrite = first.lastModified()
        first.setLastModified(firstWrite - ONE_HOUR_MS)
        val second = ExtensionLoader.transpileOrVerify(plugin).jarToLoad

        assertEquals(first, second)
        assertEquals(firstWrite - ONE_HOUR_MS, second.lastModified(), "the converted jar was not rebuilt")
    }

    @Test
    fun `a conversion is done for these bytes and these sandbox rules only`(@TempDir dir: Path) {
        val name = uniqueName()
        val plugin = File(dir.toFile(), "$name.cs3")
        writePlugin(plugin, name, "v1")
        assertFalse(PluginConversions.isDone(plugin))

        val converted = ExtensionLoader.transpileOrVerify(plugin).jarToLoad
        assertTrue(PluginConversions.isDone(plugin))
        writePlugin(plugin, name, "v2")
        assertFalse(PluginConversions.isDone(plugin), "other bytes")
        writePlugin(plugin, name, "v1")
        assertTrue(PluginConversions.isDone(plugin))

        FileSystems.newFileSystem(converted.toPath()).use { jar -> Files.writeString(jar.getPath("META-INF/shadowui.version"), "1") }
        assertFalse(PluginConversions.isDone(plugin), "older rules")
    }

    @Test
    fun `converted jar without a stamp is rebuilt`(@TempDir dir: Path) {
        val name = uniqueName()
        val plugin = File(dir.toFile(), "$name.cs3")
        writePlugin(plugin, name, "v1")
        val converted = ExtensionLoader.transpileOrVerify(plugin).jarToLoad
        PluginJarStamp.stampFileOf(converted).delete()
        converted.setLastModified(System.currentTimeMillis() - ONE_HOUR_MS)
        val staleTime = converted.lastModified()

        val rebuilt = ExtensionLoader.transpileOrVerify(plugin).jarToLoad

        assertNotEquals(staleTime, rebuilt.lastModified(), "a jar with no stamp is converted again")
        assertEquals(PluginJarStamp.digestOf(plugin), PluginJarStamp.stampFileOf(rebuilt).readText().trim())
    }

    @Test
    fun `a failed conversion of one version does not block another version`(@TempDir dir: Path) {
        val name = uniqueName()
        val plugin = File(dir.toFile(), "$name.cs3")
        writeBrokenDexPlugin(plugin, byteArrayOf(1))
        assertFailsWith<IllegalStateException> { ExtensionLoader.transpileOrVerify(plugin) }
        val repeated = assertFailsWith<IllegalStateException> { ExtensionLoader.transpileOrVerify(plugin) }
        assertTrue(repeated.message.orEmpty().contains(SKIPPED), "the same bytes are not converted twice")

        writeBrokenDexPlugin(plugin, byteArrayOf(2))
        val other = assertFailsWith<IllegalStateException> { ExtensionLoader.transpileOrVerify(plugin) }

        assertFalse(other.message.orEmpty().contains(SKIPPED), "other bytes are converted: ${other.message}")
    }

    /**
     * The real case, when both files are at hand: `CS_TEST_SOCKETADDR_V1_CS3=<older .cs3>` and
     * `CS_TEST_SOCKETADDR_V2_CS3=<newer .cs3>`. The newer version may be refused by the sandbox;
     * the older one put back after it must load from its own conversion.
     */
    @Test
    fun `real plugin put back after a newer version loads its own bytes`(@TempDir dir: Path) {
        val older = realPlugin("CS_TEST_SOCKETADDR_V1_CS3") ?: return
        val newer = realPlugin("CS_TEST_SOCKETADDR_V2_CS3") ?: return
        val plugin = File(dir.toFile(), "${uniqueName()}.cs3")
        val oldTime = System.currentTimeMillis() - ONE_DAY_MS

        older.copyTo(plugin)
        plugin.setLastModified(oldTime)
        ExtensionLoader.transpileOrVerify(plugin)
        newer.copyTo(plugin, overwrite = true)
        plugin.setLastModified(System.currentTimeMillis() + ONE_HOUR_MS)
        runCatching { ExtensionLoader.transpileOrVerify(plugin) }
        older.copyTo(plugin, overwrite = true)
        plugin.setLastModified(oldTime)

        val restored = ExtensionLoader.transpileOrVerify(plugin).jarToLoad
        assertEquals(PluginJarStamp.digestOf(older), PluginJarStamp.stampFileOf(restored).readText().trim())
    }

    private fun realPlugin(variable: String): File? = System.getenv(variable)?.let(::File)?.takeIf { it.isFile }

    /** A plugin whose `classes.dex` cannot be converted; [tail] makes each one's bytes distinct. */
    private fun writeBrokenDexPlugin(target: File, tail: ByteArray) {
        ZipOutputStream(target.outputStream()).use { zip ->
            zip.putNextEntry(ZipEntry("classes.dex"))
            zip.write(byteArrayOf(0x64, 0x65, 0x78, 0x0a, 0x30, 0x33, 0x35, 0x00) + tail)
            zip.closeEntry()
        }
    }

    private fun loadedVersion(plugin: File, name: String): String {
        val jar = ExtensionLoader.transpileOrVerify(plugin).jarToLoad
        return ZipFile(jar).use { zip ->
            val entry = zip.getEntry("com/example/$name.class") ?: error("no plugin class in ${jar.name}")
            val bytes = zip.getInputStream(entry).use { it.readBytes() }
            VERSIONS.first { marker -> String(bytes, Charsets.ISO_8859_1).contains(marker) }
                .removePrefix(VERSION_PREFIX)
        }
    }

    private fun writePlugin(target: File, name: String, version: String) {
        val className = "com/example/$name"
        ZipOutputStream(target.outputStream()).use { zip ->
            zip.putNextEntry(ZipEntry("manifest.json"))
            zip.write(
                """{"pluginClassName":"com.example.$name","internalName":"$name","name":"$name"}"""
                    .toByteArray(),
            )
            zip.closeEntry()
            zip.putNextEntry(ZipEntry("$className.class"))
            zip.write(pluginClass(className, version))
            zip.closeEntry()
        }
    }

    /** A plain class whose `version()` returns [version], so each build has distinct bytes. */
    private fun pluginClass(internalName: String, version: String): ByteArray {
        val writer = ClassWriter(ClassWriter.COMPUTE_FRAMES or ClassWriter.COMPUTE_MAXS)
        writer.visit(Opcodes.V17, Opcodes.ACC_PUBLIC, internalName, null, "java/lang/Object", null)
        writer.visitMethod(Opcodes.ACC_PUBLIC, "<init>", "()V", null, null).apply {
            visitCode()
            visitVarInsn(Opcodes.ALOAD, 0)
            visitMethodInsn(Opcodes.INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false)
            visitInsn(Opcodes.RETURN)
            visitMaxs(0, 0)
            visitEnd()
        }
        writer.visitMethod(Opcodes.ACC_PUBLIC, "version", "()Ljava/lang/String;", null, null).apply {
            visitCode()
            visitLdcInsn("$VERSION_PREFIX$version")
            visitInsn(Opcodes.ARETURN)
            visitMaxs(0, 0)
            visitEnd()
        }
        writer.visitEnd()
        return writer.toByteArray()
    }

    private fun uniqueName(): String = "ExamplePlugin" + UUID.randomUUID().toString().replace("-", "").take(12)

    private companion object {
        const val ONE_HOUR_MS = 60L * 60L * 1000L
        const val ONE_DAY_MS = 24L * ONE_HOUR_MS
        const val VERSION_PREFIX = "example-version-"
        const val SKIPPED = "Skipping previously failed"
        val VERSIONS = listOf("${VERSION_PREFIX}v1", "${VERSION_PREFIX}v2")
    }
}
