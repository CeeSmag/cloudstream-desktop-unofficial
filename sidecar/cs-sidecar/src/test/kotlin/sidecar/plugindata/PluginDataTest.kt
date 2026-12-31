package sidecar.plugindata

import sidecar.Request
import sidecar.replyMapper
import java.io.File
import java.nio.file.Files
import java.util.Base64
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

private val CINE = PluginNames("SampleCine", "SampleCine")

class PluginDataTest {
    private val app = Files.createTempDirectory("cs_plugin_data").toFile()
    private val untrusted = Side("sidecar")
    private val trusted = Side("sidecar_trusted")

    /** One of the two data folders. */
    private inner class Side(name: String) {
        val folder = app.resolve(name).apply { mkdirs() }
        val table = SettingsTable(folder.resolve("data/cloudstream.db"))
        val data get() = PluginData(folder, CINE, app.resolve("extensions"))

        fun store(vararg settings: Pair<String, String>) =
            table.write(settings.map { StoredSetting(it.first, it.second) }) { true }

        fun file(path: String, text: String = "content"): File =
            folder.resolve(path).apply { parentFile.mkdirs() }.apply { writeText(text) }

        fun files() = folder.walk().filter { it.isFile && !it.path.contains("cloudstream.db") }
            .map { it.relativeTo(folder).invariantSeparatorsPath }.toSet()
    }

    private fun install(name: String, internal: String = name) {
        val manifest = """{"name":"Shown $name","internalName":"$internal","version":1}"""
        val plugin = app.resolve("extensions/$name.cs3").apply { parentFile.mkdirs() }
        ZipOutputStream(plugin.outputStream()).use {
            it.putNextEntry(ZipEntry("manifest.json"))
            it.write(manifest.toByteArray())
        }
    }

    /** As the app does it: page by page, each as JSON; then the old copy goes. */
    private fun move(from: Side, to: Side, limits: PageLimits = PageLimits()) {
        val take = to.data.importer()
        for (page in from.data.pages(withUnknown = from === untrusted, limits)) {
            take(sentAndRead(page))
        }
        from.data.delete()
    }

    /** Through the mapper every reply is written with, and back as the other process reads it. */
    private fun sentAndRead(page: DataPage) = DataPages.read(replyMapper.readTree(replyMapper.writeValueAsBytes(page)))

    @AfterTest
    fun remove() {
        app.deleteRecursively()
    }

    @Test
    fun settings_logins_and_files_of_a_plugin_go_along_and_come_back() {
        install("SampleCine")
        val stored = mapOf("SampleCine_url" to "\"https://sample.test\"", "cine_login_token" to "\"geheim ü ✓\"")
        untrusted.store(*stored.toList().toTypedArray())
        OpenedSettings(untrusted.folder).add("SampleCine", setOf("cine_login_"))
        val files = mapOf("Extensions/SampleCine/storage/files/login.json" to "{}", "plugin_ui_SampleCine/files/a b.txt" to "")
        files.forEach { (path, text) -> untrusted.file(path, text) }

        move(untrusted, trusted)
        assertEquals(stored, trusted.table.read())
        files.forEach { (path, text) -> assertEquals(text, trusted.folder.resolve(path).readText()) }
        assertEquals(emptyMap(), untrusted.table.read())
        assertEquals(emptySet(), untrusted.files())

        // Nothing but its note says that the login is this plugin's, so the note has to go along too.
        move(trusted, untrusted)
        assertEquals(stored, untrusted.table.read())
        assertEquals(emptyMap(), trusted.table.read())
        assertEquals(emptySet(), trusted.files())
        assertTrue(files.keys.all { untrusted.folder.resolve(it).isFile })
    }

    @Test
    fun code_and_what_is_made_again_stay_behind() {
        install("SampleCine")
        val own = "Extensions/SampleCine/storage"
        untrusted.store("SampleCine_url" to "1", "trusted_plugins_set" to "[\"samplecine\"]")
        val code = listOf(
            untrusted.file("cache/plugins/SampleCine-secure.jar"),
            untrusted.file("cache/plugins/SampleCine-secure.jar.sha256"),
            untrusted.file("skiko/abc/skiko-windows-x64.dll"),
            untrusted.file("conscrypt/conscrypt.dll"),
            untrusted.file("plugin_permissions/granted.json"),
            untrusted.file("$own/files/helper.DLL"),
            untrusted.file("$own/files/notes.txt", "MZ is how a program begins"),
        )
        untrusted.file("$own/cache/page.html")
        untrusted.file("$own/files/kept.txt")

        move(untrusted, trusted)
        assertEquals(setOf("$own/files/kept.txt"), trusted.files())
        assertEquals(mapOf("SampleCine_url" to "1"), trusted.table.read())
        assertTrue(code.all { it.isFile }, "what does not go along is not deleted either")
        assertFalse(untrusted.folder.resolve("$own/cache/page.html").exists(), "but a cache is")
    }

    @Test
    fun what_others_use_is_neither_taken_away_nor_overwritten() {
        install("SampleCine")
        install("ExampleTube")
        OpenedSettings(untrusted.folder).add("SampleCine", setOf("shared_"))
        OpenedSettings(untrusted.folder).add("ExampleTube", setOf("shared_", "tube_"))
        untrusted.store("SampleCine_url" to "new", "shared_a" to "1", "shared_b" to "1", "tube_token" to "theirs", "nobody_x" to "x")
        trusted.store("SampleCine_url" to "old", "shared_a" to "kept")

        move(untrusted, trusted)
        assertEquals(
            mapOf("SampleCine_url" to "new", "shared_a" to "kept", "shared_b" to "1", "nobody_x" to "x"),
            trusted.table.read(),
            "`nobody_x` may be this plugin's, so it is copied, but not taken away",
        )
        assertEquals(
            mapOf("shared_a" to "1", "shared_b" to "1", "tube_token" to "theirs", "nobody_x" to "x"),
            untrusted.table.read(),
        )
    }

    @Test
    fun a_setting_that_may_be_another_trusted_plugins_does_not_go_to_the_untrusted_side() {
        install("SampleCine")
        trusted.store("SampleCine_url" to "1", "nobody_token" to "secret")
        move(trusted, untrusted)
        assertEquals(mapOf("SampleCine_url" to "1"), untrusted.table.read())
        assertEquals(mapOf("nobody_token" to "secret"), trusted.table.read())
    }

    @Test
    fun a_made_up_page_changes_nothing_of_another_plugin() {
        install("SampleCine")
        install("ExampleTube")
        OpenedSettings(trusted.folder).add("ExampleTube", setOf("tube_"))
        trusted.store("tube_server" to "right", "ExampleTube_a" to "right", "trusted_plugins_set" to "[]")
        val claimed = setOf("tube_", "ExampleTube_", "trusted_plugins_", "")
        val settings = listOf("tube_server", "ExampleTube_a", "ExampleTube_b", "trusted_plugins_set").map { StoredSetting(it, "wrong") }
        trusted.data.importer()(DataPage(claimed, settings, emptyList(), done = true))
        assertEquals(mapOf("tube_server" to "right", "ExampleTube_a" to "right", "trusted_plugins_set" to "[]"), trusted.table.read())
    }

    @Test
    fun a_made_up_page_writes_nowhere_but_among_the_plugins_files() {
        install("SampleCine")
        val bad = listOf(
            "own/../../cache/plugins/ExampleTube-secure.jar", "own/..", "own", "", "/etc/x", "own//x", "own/C:/x", "own/a\\..\\b",
            "own/x.txt:stream", "own/nul", "own/x.", "elsewhere/x", "own/x.dll", "own/x.JAR",
        )
        val before = trusted.files()
        for (path in bad) {
            val page = DataPage(emptySet(), emptyList(), listOf(FilePart(path, 0, "", last = true)), done = true)
            assertFailsWith<IllegalArgumentException>(path) { trusted.data.importer()(page) }
        }
        val program = FilePart("own/x.txt", 0, Base64.getEncoder().encodeToString("MZ..".toByteArray()), last = true)
        assertFailsWith<IllegalArgumentException> { trusted.data.importer()(DataPage(emptySet(), emptyList(), listOf(program), true)) }
        val late = FilePart("own/x.txt", 5, "", last = true)
        assertFailsWith<Exception> { trusted.data.importer()(DataPage(emptySet(), emptyList(), listOf(late), true)) }
        assertEquals(before, trusted.files())
    }

    @Test
    fun large_files_and_settings_arrive_whole() {
        install("SampleCine")
        val bytes = ByteArray(100_000) { (it % 251 + 1).toByte() }
        val exact = ByteArray(8192) { 7 }
        untrusted.file("Extensions/SampleCine/storage/files/large.bin").writeBytes(bytes)
        untrusted.file("Extensions/SampleCine/storage/files/exact.bin").writeBytes(exact)
        val settings = (0 until 50).associate { "SampleCine_$it" to "x".repeat(it * 200) }
        untrusted.store(*settings.toList().toTypedArray())
        move(untrusted, trusted, PageLimits(characters = 5_000, fileBytes = 4096))
        assertContentEquals(bytes, trusted.folder.resolve("Extensions/SampleCine/storage/files/large.bin").readBytes())
        assertContentEquals(exact, trusted.folder.resolve("Extensions/SampleCine/storage/files/exact.bin").readBytes())
        assertEquals(settings, trusted.table.read())
    }

    /** A plugin could plant a link and have the app copy or delete what it cannot reach itself. */
    @Test
    fun links_are_neither_followed_nor_taken_along() {
        install("SampleCine")
        val secret = app.resolve("elsewhere").apply { mkdirs() }.resolve("secret.txt").apply { writeText("not yours") }
        val own = untrusted.file("Extensions/SampleCine/storage/files/own.txt").parentFile
        link(own.resolve("inside"), secret.parentFile)
        link(untrusted.folder.resolve("plugin_ui_SampleCine"), secret.parentFile)
        move(untrusted, trusted)
        assertTrue(secret.isFile)
        assertTrue(trusted.files().none { "secret" in it }, trusted.files().toString())
        assertFalse(own.resolve("own.txt").exists())
    }

    private fun link(at: File, to: File) {
        if (File.separatorChar == '\\') {
            val made = ProcessBuilder("cmd", "/c", "mklink", "/J", at.path, to.path).redirectErrorStream(true).start()
            made.inputStream.readAllBytes()
            check(made.waitFor() == 0) { "no junction" }
        } else {
            Files.createSymbolicLink(at.toPath(), to.toPath())
        }
    }

    @Test
    fun what_was_deleted_cannot_be_read_out_of_the_file_any_more() {
        install("SampleCine")
        untrusted.store("SampleCine_token" to "a-very-secret-login", "ExampleTube_x" to "y")
        move(untrusted, trusted)
        for (file in untrusted.folder.resolve("data").listFiles().orEmpty()) {
            assertFalse(file.readBytes().toString(Charsets.ISO_8859_1).contains("a-very-secret-login"), file.name)
        }
        assertEquals("a-very-secret-login", trusted.table.read()["SampleCine_token"])
    }

    @Test
    fun a_table_that_is_broken_holds_nothing_and_stops_nothing() {
        install("SampleCine")
        untrusted.file("data/cloudstream.db", "this is no table at all, ".repeat(100))
        untrusted.file("Extensions/SampleCine/storage/files/kept.txt")
        move(untrusted, trusted)
        assertTrue(trusted.folder.resolve("Extensions/SampleCine/storage/files/kept.txt").isFile)
    }

    @Test
    fun the_name_in_the_plugins_manifest_counts() {
        install("file_0123", internal = "SampleCine")
        assertEquals(PluginNames("file_0123", "SampleCine"), PluginNames.of(app.resolve("extensions/file_0123.cs3")))
        val broken = app.resolve("extensions/Broken.cs3").apply { writeText("no archive") }
        assertEquals(PluginNames("Broken", "Broken"), PluginNames.of(broken))
    }

    /** Race test: the other plugins of a folder go on storing settings while one plugin's come and go. */
    @Test
    fun others_can_store_settings_while_a_plugin_changes_sides() {
        install("SampleCine")
        untrusted.store("SampleCine_url" to "1")
        trusted.store("ExampleTube_start" to "1")
        val writers = 4
        val writes = 60
        val pool = Executors.newFixedThreadPool(writers)
        val done = (0 until writers).map { writer ->
            val side = if (writer % 2 == 0) untrusted else trusted
            pool.submit(Callable { repeat(writes) { side.store("Tube${writer}_$it" to "$it") } })
        }
        repeat(8) {
            move(untrusted, trusted)
            move(trusted, untrusted)
        }
        done.forEach { it.get() }
        pool.shutdown()
        assertEquals("1", untrusted.table.read()["SampleCine_url"])
        for (writer in 0 until writers) {
            val stored = (if (writer % 2 == 0) untrusted else trusted).table.read()
            assertEquals(writes, stored.keys.count { it.startsWith("Tube${writer}_") }, "writer $writer lost settings")
        }
    }

    @Test
    fun every_part_of_a_page_arrives_and_a_damaged_page_is_refused() {
        val page = DataPage(
            setOf("cine_", "shared_ü"),
            listOf(StoredSetting("a", "1", onlyIfMissing = true), StoredSetting("b", "")),
            listOf(FilePart("own/a b.txt", 5_000_000_000, "AAE=", last = true), FilePart("own/c", 0, "", last = false)),
            done = true,
        )
        assertEquals(page, sentAndRead(page))

        val whole = replyMapper.writeValueAsString(page)
        val damages = listOf("\"opened\"" to "\"other\"", "\"1\"" to "1", "true" to "\"true\"", "5000000000" to "0.5", "\"cine_\"" to "null", "\"done\":true" to "\"done\":null")
        for ((part, damaged) in damages) {
            assertTrue(part in whole, part)
            assertFailsWith<IllegalArgumentException>(damaged) { DataPages.read(replyMapper.readTree(whole.replace(part, damaged))) }
        }
    }

    @Test
    fun a_process_started_again_in_the_middle_says_so_instead_of_beginning_anew() {
        val requests = PluginDataRequests(untrusted.folder)
        fun call(method: String, json: String) = requests.handle(Request(null, method, replyMapper.readTree(json)))
        assertFailsWith<IllegalStateException> { call("export_plugin_data", """{"first":false,"withUnknown":true}""") }
        assertFailsWith<IllegalStateException> { call("import_plugin_data", """{"first":false,"page":{}}""") }
        assertFailsWith<IllegalStateException> { call("load_extension", "{}") }
        assertEquals("pong", call("ping", "{}"))
    }
}
