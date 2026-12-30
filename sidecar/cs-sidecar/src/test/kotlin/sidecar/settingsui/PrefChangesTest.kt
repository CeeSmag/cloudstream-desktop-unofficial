package sidecar.settingsui

import com.lagradost.common.storage.DesktopDataStore
import sidecar.SidecarPrefStore
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Whether a visit to a plugin's settings changed something, on the sidecar's real store. */
class PrefChangesTest {

    /** Stored by an earlier process: on the disk, and not yet in this one's memory. */
    @BeforeTest
    fun storedEarlier() {
        DesktopDataStore.isPreCacheLoaded = false
        SidecarPrefStore.write(STORED, "\"hd\"")
        DesktopDataStore.rawKeyCache.remove(STORED)
    }

    @AfterTest
    fun cleanUp() = listOf(STORED, NEW).forEach(SidecarPrefStore::remove)

    /** Without the fix the first visit of every new process reloaded the plugin. */
    @Test
    fun `a setting that is only read is no change`() {
        val changes = PrefChanges(SidecarPrefStore)
        assertEquals("hd", DesktopDataStore.getKey<String>(STORED))

        assertFalse(changes.any())
        assertFalse(changes.write())
    }

    @Test
    fun `a stored setting that is changed or taken away is one`() {
        val changed = PrefChanges(SidecarPrefStore)
        DesktopDataStore.rawKeyCache[STORED] = "\"sd\""
        assertTrue(changed.any() && changed.write())
        assertEquals("\"sd\"", onDisk(STORED))

        val removed = PrefChanges(SidecarPrefStore)
        DesktopDataStore.rawKeyCache.remove(STORED)
        assertTrue(removed.any() && removed.write())
        assertNull(onDisk(STORED))
    }

    @Test
    fun `a new setting is one, and a value not yet on the disk is not lost`() {
        DesktopDataStore.rawKeyCache[STORED] = "\"newer\""
        val changes = PrefChanges(SidecarPrefStore)
        assertEquals("\"newer\"", DesktopDataStore.rawKeyCache[STORED])

        DesktopDataStore.rawKeyCache[NEW] = "1"
        assertTrue(changes.any() && changes.write())
        assertEquals("1", onDisk(NEW))
    }

    private fun onDisk(key: String): String? {
        DesktopDataStore.rawKeyCache.remove(key)
        return SidecarPrefStore.read(key)
    }

    private companion object {
        const val STORED = "ExampleTube_quality"
        const val NEW = "ExampleTube_added"
    }
}
