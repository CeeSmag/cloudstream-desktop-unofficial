package sidecar

import com.example.catalog.CatalogByName
import com.example.catalog.CatalogResults
import com.lagradost.cloudstream3.app
import com.lagradost.cloudstream3.mapper
import com.lagradost.runtime.loader.CompatPluginClassLoader
import com.lagradost.runtime.loader.PluginBytecodeTransformer
import com.lagradost.runtime.loader.SafePluginClassLoader
import com.lagradost.runtime.security.PluginSecurityVerifier
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.io.path.createTempDirectory
import kotlin.reflect.KClass
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNotSame
import kotlin.test.assertNull

/**
 * Plugins describe an answer that is a JSON array as a class of their own: `class Results :
 * ArrayList<Item>()`. Jackson asks Kotlin reflection about it, which looks the types in the
 * signatures of `ArrayList` up through the plugin's loader, `readObject(ObjectInputStream)` among
 * them. Here such classes go the app's way: transformed, verified, loaded untrusted from a jar, and
 * read by the response parser of `app` with the sidecar's log around it.
 */
class PluginCollectionReadTest {
    private val folder = createTempDirectory("plugin-collections").toFile()
    private val loader = untrustedLoader()
    private val parser = DeserializationAudit.wrapResponseParser(assertNotNull(app.responseParser))

    @AfterTest
    fun cleanUp() {
        loader.close()
        folder.deleteRecursively()
    }

    @Test
    fun `a JSON array is read into a plugin's own list class`() {
        val read = parser.parseSafe(ARRAY, pluginClass(CatalogResults::class))

        val results = assertNotNull(read, "the answer was thrown away") as List<*>
        assertEquals(2, results.size)
        assertEquals("CatalogEntry(id=7, title=Example Film, qualities=[1080p, 720p])", results.first().toString())
        assertEquals("CatalogEntry(id=8, title=Second Film, qualities=null)", results.last().toString())
        assertEquals(mapper.readTree(ARRAY).size(), mapper.readTree(parser.writeValueAsString(results)).size())
    }

    @Test
    fun `a JSON object is read into a plugin's own map class`() {
        val read = parser.parseSafe("""{"first":{"id":7,"title":"Example Film"}}""", pluginClass(CatalogByName::class))

        val entries = assertNotNull(read, "the answer was thrown away") as Map<*, *>
        assertEquals("CatalogEntry(id=7, title=Example Film, qualities=null)", entries["first"].toString())
    }

    @Test
    fun `an answer of the wrong shape is still refused`() {
        assertNull(parser.parseSafe("""{"error":"none"}""", pluginClass(CatalogResults::class)))
    }

    /** [own] as the plugin has it: the same bytes, defined by the plugin's loader. */
    private fun pluginClass(own: KClass<*>): KClass<out Any> {
        val loaded = loader.loadClass(own.java.name)
        assertNotSame(own.java, loaded, "must come from the plugin's jar")
        return loaded.kotlin
    }

    private fun untrustedLoader(): CompatPluginClassLoader {
        val jar = File(folder, "catalog-plugin.jar")
        ZipOutputStream(jar.outputStream()).use { zip ->
            for (name in listOf("CatalogResults", "CatalogByName", "CatalogEntry")) {
                val entry = "com/example/catalog/$name.class"
                zip.putNextEntry(ZipEntry(entry))
                zip.write(assertNotNull(javaClass.classLoader.getResourceAsStream(entry)).use { it.readBytes() })
                zip.closeEntry()
            }
        }
        PluginBytecodeTransformer.transform(jar)
        PluginSecurityVerifier.verifyJar(jar, "catalog-plugin", isTrusted = false)
        return CompatPluginClassLoader(arrayOf(jar.toURI().toURL()), SafePluginClassLoader(javaClass.classLoader, isTrusted = false))
    }

    private companion object {
        const val ARRAY = """[{"id":7,"title":"Example Film","qualities":["1080p","720p"],"unknown":1},{"id":8,"title":"Second Film"}]"""
    }
}
