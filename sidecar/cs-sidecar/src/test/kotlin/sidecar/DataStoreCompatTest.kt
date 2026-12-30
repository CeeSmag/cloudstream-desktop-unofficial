package sidecar

import android.app.Application
import com.lagradost.cloudstream3.AcraApplication
import com.lagradost.cloudstream3.CloudStreamApp
import com.lagradost.cloudstream3.utils.DOWNLOAD_HEADER_CACHE
import com.lagradost.cloudstream3.utils.DataStore
import com.lagradost.cloudstream3.utils.DataStore.containsKey
import com.lagradost.cloudstream3.utils.DataStore.getKey
import com.lagradost.cloudstream3.utils.DataStore.getKeys
import com.lagradost.cloudstream3.utils.DataStore.removeKey
import com.lagradost.cloudstream3.utils.DataStore.removeKeys
import com.lagradost.cloudstream3.utils.DataStore.setKey
import com.lagradost.cloudstream3.utils.DataStore.toKotlinObject
import com.lagradost.cloudstream3.utils.DataStoreHelper
import com.lagradost.cloudstream3.utils.DataStoreHelper.fixVisual
import com.lagradost.cloudstream3.utils.DataStoreHelper.toYear
import com.lagradost.cloudstream3.utils.PREFERENCES_NAME
import com.lagradost.cloudstream3.utils.PreferenceDelegate
import com.lagradost.cloudstream3.utils.RESULT_RESUME_WATCHING
import com.lagradost.cloudstream3.utils.UserPreferenceDelegate
import com.lagradost.common.platform.PlatformPaths
import com.lagradost.common.storage.DesktopDataStore
import java.util.Calendar
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class DataStoreCompatTest {
    private val cleanupPrefix = "test_ds_compat_"

    @BeforeTest
    @AfterTest
    fun cleanKeys() {
        DesktopDataStore.rawKeyCache.keys
            .filter { cleanupPrefix in it }
            .forEach { SidecarPrefStore.remove(it) }
        // Also clear any prior-run rows already in SQLite before store init ran.
        DesktopDataStore.getAllKeysWithPrefix("")
            .filter { cleanupPrefix in it }
            .forEach { SidecarPrefStore.remove(it) }
    }

    /** They convert plugins and store settings, and used to leave both in the folders of whoever ran them. */
    @Test
    fun `tests keep their data in a folder of their own`() {
        val home = checkNotNull(System.getProperty("tests.home")) { "the build file sets it, with the folders that follow from it" }
        assertTrue(PlatformPaths.appDataDir.startsWith(home), "${PlatformPaths.appDataDir}")
    }

    @Test
    fun `CloudStreamApp extends Application and preserves folder isolation on setKey and getKey`() {
        assertTrue(Application::class.java.isAssignableFrom(CloudStreamApp::class.java))
        assertNotNull(CloudStreamApp.context)

        val folder = "${cleanupPrefix}folder"
        val key = "${cleanupPrefix}token"
        CloudStreamApp.setKey(key, "root-val")
        CloudStreamApp.setKey(folder, key, "folder-val")

        assertEquals("root-val", CloudStreamApp.getKey<String>(key))
        assertEquals("folder-val", CloudStreamApp.getKey<String>(folder, key))
        assertEquals("default-val", CloudStreamApp.getKey(folder, "${cleanupPrefix}missing", "default-val"))
        assertEquals("folder-val", CloudStreamApp.getKeyClass("$folder/$key", String::class.java))

        val keys = CloudStreamApp.getKeys(folder).orEmpty()
        assertTrue(keys.any { it == "$folder/$key" }, "expected $folder/$key in $keys")

        val removed = CloudStreamApp.removeKeys(folder)
        assertTrue((removed ?: 0) >= 1)
        assertNull(CloudStreamApp.getKey<String>(folder, key))
        assertEquals("root-val", CloudStreamApp.getKey<String>(key))

        CloudStreamApp.removeKey(key)
        assertNull(CloudStreamApp.getKey<String>(key))
    }

    @Test
    fun `AcraApplication delegates all key operations to CloudStreamApp instead of no-ops`() {
        val folder = "${cleanupPrefix}acra"
        val key = "${cleanupPrefix}item"
        AcraApplication.setKey(key, 42)
        AcraApplication.setKey(folder, key, "hello")

        assertEquals(42, AcraApplication.getKey<Int>(key))
        assertEquals("hello", AcraApplication.getKey<String>(folder, key))
        assertEquals(99, AcraApplication.getKey("${cleanupPrefix}absent", 99))
        assertEquals("fallback", AcraApplication.getKey(folder, "${cleanupPrefix}absent", "fallback"))

        AcraApplication.removeKeys(folder)
        assertNull(AcraApplication.getKey<String>(folder, key))
        AcraApplication.removeKey(key)
        assertNull(AcraApplication.getKey<Int>(key))
    }

    @Test
    fun `DataStore exposes top-level constants, Editor, PreferenceDelegate, and toKotlinObject`() {
        assertEquals("rebuild_preference", PREFERENCES_NAME)
        assertEquals("download_header_cache", DOWNLOAD_HEADER_CACHE)
        assertEquals("result_resume_watching_2", RESULT_RESUME_WATCHING)

        val ctx = assertNotNull(CloudStreamApp.context)
        val rawKey = "${cleanupPrefix}editor_flag"
        DataStore.editor(ctx).apply {
            setKeyRaw(rawKey, true)
            apply()
        }
        assertTrue(ctx.containsKey(rawKey))
        ctx.removeKey(rawKey)

        var delegated by PreferenceDelegate("${cleanupPrefix}pref_delegate", "init")
        assertEquals("init", delegated)
        delegated = "updated"
        assertEquals("updated", delegated)
        assertEquals("updated", CloudStreamApp.getKey<String>("${cleanupPrefix}pref_delegate"))

        var userDelegated by UserPreferenceDelegate("${cleanupPrefix}user_pref", 7)
        assertEquals(7, userDelegated)
        userDelegated = 11
        assertEquals(11, userDelegated)

        @Suppress("DEPRECATION")
        val parsed = """{"position":10,"duration":100}""".toKotlinObject<DataStoreHelper.PosDur>()
        assertEquals(DataStoreHelper.PosDur(10, 100), parsed)
    }

    @Test
    fun `DataStoreHelper PosDur fixVisual, toYear, and openBrowser no-op work safely`() {
        assertEquals(DataStoreHelper.PosDur(0, 100), DataStoreHelper.PosDur(1, 100).fixVisual())
        assertEquals(DataStoreHelper.PosDur(5, 100), DataStoreHelper.PosDur(3, 100).fixVisual())
        assertEquals(DataStoreHelper.PosDur(50, 100), DataStoreHelper.PosDur(50, 100).fixVisual())
        assertEquals(DataStoreHelper.PosDur(100, 100), DataStoreHelper.PosDur(96, 100).fixVisual())
        assertEquals(DataStoreHelper.PosDur(0, 0), DataStoreHelper.PosDur(10, 0).fixVisual())

        val cal = Calendar.getInstance().apply { time = 2024.toYear() }
        assertEquals(2024, cal.get(Calendar.YEAR))

        // Must never throw or launch a desktop browser.
        CloudStreamApp.openBrowser("https://example.test/watch")
        CloudStreamApp.openBrowser("https://example.test/watch", null)
    }

    @Test
    fun `race concurrent DataStore reads, writes, and folder removals across 8 threads`() {
        val threads = 8
        val iterations = 40
        val start = CountDownLatch(1)
        val done = CountDownLatch(threads)
        val failure = AtomicReference<Throwable?>(null)

        for (t in 0 until threads) {
            thread(isDaemon = true) {
                try {
                    start.await(5, TimeUnit.SECONDS)
                    val folder = "${cleanupPrefix}race_$t"
                    for (i in 0 until iterations) {
                        val key = "k_$i"
                        CloudStreamApp.setKey(folder, key, "v_${t}_$i")
                        val read = CloudStreamApp.getKey<String>(folder, key)
                        if (read != "v_${t}_$i") {
                            throw AssertionError("expected v_${t}_$i, got $read")
                        }
                    }
                    val keys = CloudStreamApp.getKeys(folder).orEmpty()
                    if (keys.size < iterations) {
                        throw AssertionError("expected at least $iterations keys, got ${keys.size}")
                    }
                    CloudStreamApp.removeKeys(folder)
                    if (CloudStreamApp.getKey<String>(folder, "k_0") != null) {
                        throw AssertionError("expected $folder/k_0 to be removed")
                    }
                } catch (error: Throwable) {
                    failure.compareAndSet(null, error)
                } finally {
                    done.countDown()
                }
            }
        }

        start.countDown()
        assertTrue(done.await(15, TimeUnit.SECONDS), "concurrent DataStore threads must finish without deadlock")
        assertNull(failure.get(), "concurrent DataStore failed: ${failure.get()}")
        assertFalse(CloudStreamApp.getKeys("${cleanupPrefix}race_0").orEmpty().isNotEmpty())
    }
}
