package sidecar

import android.content.Context
import android.content.SharedPreferences
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Shaped like HomeMedia: the plugin opens one file and hands it to its provider. */
class DemoProvider(private val prefs: SharedPreferences) {
    fun url(): String? = prefs.getString("url", "")
    fun password(): String? = prefs.getString("password", null)
    fun enabled(): Boolean = prefs.getBoolean("enabled", true)
    fun limit(): Int = prefs.getInt("limit", 7)

    /** Shaped like AddonHubA: `"addon"`, then keys built at run time. */
    fun addons(): List<String> = (0 until 3).mapNotNull { index ->
        val key = if (index == 0) "addon" else "addon" + (index + 1)
        prefs.getString(key, null)
    }

    fun built(index: Int): String? = prefs.getString("dyn_$index", null)
}

class DemoPlugin {
    fun load(context: Context): DemoProvider = DemoProvider(context.getSharedPreferences("Demo", 0))
}

/** A second file read where it is opened, and a library's file that is not a setting. */
class DemoReader {
    fun zoom(context: Context): Int = context.getSharedPreferences("demo_reader", 0).getInt("zoom", 100)
    fun donation(context: Context): Long =
        context.getSharedPreferences("example-a_donation_prefs", 0).getLong("last_shown", 0L)
}

/** Shaped like example-owner-a's donation library: opens its file in one method, reads it in another. */
class DonationLike(context: Context) {
    private val prefs = context.getSharedPreferences("example-a_donation_prefs", 0)
    fun lastShown(): Long = prefs.getLong("last_shown", 0L)
}

class MapStore(val values: MutableMap<String, String> = mutableMapOf()) : PrefStore {
    override fun read(storageKey: String) = values[storageKey]
    override fun write(storageKey: String, json: String) {
        values[storageKey] = json
    }
    override fun remove(storageKey: String) {
        values.remove(storageKey)
    }
}

private fun bytesOf(type: Class<*>): ByteArray =
    type.getResourceAsStream(type.simpleName + ".class")!!.use { it.readBytes() }

private fun code(vararg types: Class<*>) = PluginCode("Demo") { types.map(::bytesOf).asSequence() }

class PluginSettingsTest {
    private val noneRead = ReadKeys { emptyMap() }

    @Test
    fun scan_finds_constant_keys_defaults_and_files() {
        val scan = PluginSettingsScan.scan(sequenceOf(bytesOf(DemoProvider::class.java), bytesOf(DemoPlugin::class.java)))
        val keys = scan.keys.associateBy { it.key }
        assertEquals(setOf("Demo"), scan.files)
        assertEquals(setOf("url", "password", "enabled", "limit", "addon"), keys.keys)
        assertEquals("", keys.getValue("url").default)
        assertNull(keys.getValue("password").default)
        assertEquals(true, keys.getValue("enabled").default)
        assertEquals("bool", keys.getValue("enabled").kind)
        assertEquals(7, keys.getValue("limit").default)
        assertNull(keys.getValue("url").source, "the provider's prefs come from a field")
    }

    @Test
    fun scan_attributes_a_key_to_the_file_its_method_opened() {
        val scan = PluginSettingsScan.scan(sequenceOf(bytesOf(DemoReader::class.java)))
        val zoom = scan.keys.single { it.key == "zoom" }
        assertEquals(PrefSource.Named("demo_reader"), zoom.source)
        assertEquals(100, zoom.default)
    }

    @Test
    fun list_puts_unknown_keys_in_the_only_file_and_leaves_library_files_out() {
        val settings = PluginSettings(MapStore(), noneRead).list(code(DemoProvider::class.java, DemoPlugin::class.java))
        assertEquals(listOf("url", "password", "enabled", "limit", "addon"), settings.map { it.key })
        assertTrue(settings.all { it.file == "Demo_" && !it.seen })
    }

    @Test
    fun a_key_goes_to_the_file_its_own_class_opens() {
        val scan = PluginSettingsScan.scan(sequenceOf(bytesOf(DonationLike::class.java)))
        assertEquals(PrefSource.Named("example-a_donation_prefs"), scan.keys.single().source)
        val settings = PluginSettings(MapStore(), noneRead)
            .list(code(DemoProvider::class.java, DemoPlugin::class.java, DonationLike::class.java))
        assertTrue(settings.none { it.key == "last_shown" }, "library keys are not settings")
        assertTrue(settings.any { it.file == "Demo_" && it.key == "url" })
    }

    @Test
    fun list_drops_unknown_keys_when_the_plugin_opens_several_files() {
        val settings = PluginSettings(MapStore(), noneRead)
            .list(code(DemoProvider::class.java, DemoPlugin::class.java, DemoReader::class.java))
        assertEquals(listOf("demo_reader_" to "zoom"), settings.map { it.file to it.key })
    }

    @Test
    fun list_adds_keys_the_plugin_read_while_running() {
        val read = ReadKeys { prefix -> if (prefix == "Demo_") mapOf("server" to ("String" to "x")) else emptyMap() }
        val settings = PluginSettings(MapStore(), read).list(code(DemoPlugin::class.java))
        val server = settings.single { it.key == "server" }
        assertTrue(server.seen)
        assertEquals("x", server.default?.asText())
    }

    @Test
    fun save_writes_json_by_kind_and_list_shows_it() {
        val store = MapStore()
        val settings = PluginSettings(store, noneRead)
        val plugin = code(DemoProvider::class.java, DemoPlugin::class.java)
        settings.save(
            plugin,
            listOf(
                PluginSettingChange("Demo_", "url", "https://media.test"),
                PluginSettingChange("Demo_", "enabled", "false"),
                PluginSettingChange("Demo_", "limit", " 12 "),
            ),
        )
        assertEquals("\"https://media.test\"", store.values["Demo_url"])
        assertEquals("false", store.values["Demo_enabled"])
        assertEquals("12", store.values["Demo_limit"])
        assertEquals("https://media.test", settings.list(plugin).single { it.key == "url" }.value?.asText())
    }

    @Test
    fun save_with_null_removes_the_value() {
        val store = MapStore(mutableMapOf("Demo_url" to "\"old\""))
        PluginSettings(store, noneRead).save(code(DemoPlugin::class.java, DemoProvider::class.java), listOf(PluginSettingChange("Demo_", "url", null)))
        assertNull(store.values["Demo_url"])
    }

    @Test
    fun save_refuses_unlisted_keys_and_wrong_kinds_and_writes_nothing() {
        val store = MapStore()
        val settings = PluginSettings(store, noneRead)
        val plugin = code(DemoProvider::class.java, DemoPlugin::class.java)
        assertFailsWith<IllegalArgumentException> {
            settings.save(plugin, listOf(PluginSettingChange("Other_", "url", "x")))
        }
        assertFailsWith<IllegalArgumentException> {
            settings.save(plugin, listOf(PluginSettingChange("Demo_", "url", "ok"), PluginSettingChange("Demo_", "limit", "many")))
        }
        assertTrue(store.values.isEmpty())
    }

    @Test
    fun app_preference_files_are_renamed_to_the_plugin() {
        assertEquals("CartoonSiteA_", PluginSettings.prefixOf("rebuild_preference", "CartoonSiteA"))
        assertEquals("CartoonSiteA_", PluginSettings.prefixOf("com.example_preferences", "CartoonSiteA"))
        assertEquals("AddonHubB Settings_", PluginSettings.prefixOf("AddonHubB Settings", "AddonHubB"))
    }
}

/**
 * `CS_TEST_HOMEMEDIA_JAR=<the real media-server plugin's -jvm.jar>` with `CS_TEST_HOMEMEDIA_NAME=<its
 * internal name>` adds a check on the real plugin (its names come from the environment, never from
 * this file: RULES.md, "No plugin or repository names").
 */
class PluginSettingsRealPluginTest {
    @Test
    fun scan_lists_homemedias_settings_from_its_real_jar() {
        val path = System.getenv("CS_TEST_HOMEMEDIA_JAR") ?: return
        val name = System.getenv("CS_TEST_HOMEMEDIA_NAME") ?: return
        val classes = java.util.zip.ZipFile(path).use { zip ->
            zip.entries().asSequence().filter { it.name.endsWith(".class") }
                .map { entry -> zip.getInputStream(entry).use { it.readBytes() } }.toList()
        }
        val scan = PluginSettingsScan.scan(classes.asSequence())
        println("files=${scan.files} app=${scan.usesAppPrefs} keys=${scan.keys}")
        val listed = PluginSettings(MapStore(), ReadKeys { emptyMap() })
            .list(PluginCode(name) { classes.asSequence() })
            .map { it.file + it.key }
        for (key in listOf("url", "username", "password", "apiKey")) {
            assertTrue("${name}_$key" in listed, "$key missing from $listed")
        }
        assertTrue(listed.none { "donation" in it }, "a library's own keys were listed: $listed")
    }
}

class SettingsLogTest {
    @Test
    fun a_settings_save_is_logged_without_its_values() {
        val params = com.fasterxml.jackson.module.kotlin.jacksonObjectMapper().readTree(
            """{"path":"C:/data/extensions/HomeMedia_10.cs3","changes":[{"file":"HomeMedia_","key":"password","value":"hunter2"}]}""",
        )
        val logged = loggedParams("save_plugin_settings", params)
        assertTrue("hunter2" !in logged, logged)
        assertTrue("password" in logged && "HomeMedia_10.cs3" in logged, logged)
    }
}
