package sidecar.plugindata

import java.nio.file.Files
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

private fun files(name: String, vararg prefixes: String) = OpenedFiles(PluginNames(name, name), prefixes.toSet())

class SettingOwnersTest {
    private val owners = SettingOwners(
        files("SampleCine", "SampleCine_", "cine_login_", "shared_player_", "settings_", "ExampleTube_"),
        listOf(files("ExampleTube", "tube_", "shared_player_"), files("Sample", "Sample_"), files("SampleCine_Extra")),
    )

    @Test
    fun a_setting_belongs_to_the_plugins_that_open_its_file() {
        assertEquals(Owner.THIS, owners.ownerOf("SampleCine_url"), "in the file named after it")
        assertEquals(Owner.THIS, owners.ownerOf("cine_login_token"), "in a file only it opens")
        assertEquals(Owner.SHARED, owners.ownerOf("shared_player_volume"))
        assertEquals(Owner.ANOTHER, owners.ownerOf("tube_token"))
        assertEquals(Owner.UNKNOWN, owners.ownerOf("somebody_token"))
    }

    @Test
    fun the_longest_name_decides_when_one_begins_with_the_other() {
        assertEquals(Owner.ANOTHER, owners.ownerOf("SampleCine_Extra_token"))
        assertEquals(Owner.ANOTHER, owners.ownerOf("Sample_token"))
        val shorter = SettingOwners(files("Sample"), listOf(files("SampleCine"), files("Sample_Cine")))
        assertEquals(Owner.ANOTHER, shorter.ownerOf("Sample_Cine_token"))
        assertEquals(Owner.UNKNOWN, shorter.ownerOf("Samples_token"))
        assertEquals(Owner.THIS, shorter.ownerOf("Sample_token"))
    }

    @Test
    fun a_plugin_cannot_claim_what_bears_anothers_name_nor_the_files_of_the_app() {
        assertEquals(Owner.ANOTHER, owners.ownerOf("ExampleTube_token"), "it opened that file, but it is not its own")
        assertEquals(Owner.UNKNOWN, owners.ownerOf("settings_theme"))
        assertEquals(Owner.UNKNOWN, owners.ownerOf("rebuild_preference_x"))
    }

    @Test
    fun which_plugins_are_trusted_never_goes_along() {
        val greedy = SettingOwners(files("trusted", "trusted_", "trusted_plugins_"), emptyList())
        assertEquals(Owner.ANOTHER, greedy.ownerOf("trusted_plugins_set"))
    }
}

class OpenedSettingsTest {
    private val root = Files.createTempDirectory("cs_opened").toFile()

    @kotlin.test.AfterTest
    fun remove() {
        root.deleteRecursively()
    }

    @Test
    fun every_file_a_plugin_opens_is_noted_once_and_kept_over_restarts() {
        var opened = setOf("SampleCine_")
        fun start() = OpenedSettingsWatch(OpenedSettings(root)) { opened }.apply { runs("/x/extensions/SampleCine.cs3") }
        val first = start()
        first.look()
        opened = setOf("SampleCine_", "cine_login_")
        first.look()
        assertEquals(opened, OpenedSettings(root).of("SampleCine"))
        opened = setOf("later_")
        start().look()
        assertEquals(setOf("SampleCine_", "cine_login_", "later_"), OpenedSettings(root).of("SampleCine"))
        assertNull(OpenedSettings(root).of("ExampleTube"), "one that has not run has no note")
        OpenedSettings(root).forget("SampleCine")
        assertNull(OpenedSettings(root).of("SampleCine"))
    }

    @Test
    fun a_note_that_cannot_be_written_does_not_fail_the_call() {
        root.resolve("opened_settings").writeText("a file where the folder should be")
        val watch = OpenedSettingsWatch(OpenedSettings(root)) { setOf("SampleCine_") }
        watch.runs("/x/extensions/SampleCine.cs3")
        watch.look()
        root.resolve("opened_settings").delete()
        watch.look()
        assertEquals(setOf("SampleCine_"), OpenedSettings(root).of("SampleCine"), "tried again")
    }

    @Test
    fun a_name_with_line_breaks_adds_no_other_name() {
        OpenedSettings(root).add("SampleCine", setOf("a\nExampleTube_", "b_"))
        assertEquals(setOf("b_"), OpenedSettings(root).of("SampleCine"))
    }
}
