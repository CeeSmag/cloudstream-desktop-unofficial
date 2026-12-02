package sidecar

import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.Switch
import android.widget.TextView
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.fragment.app.DialogFragment
import com.lagradost.cloudstream3.plugins.Plugin
import com.lagradost.common.storage.DesktopDataStore
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNotNull
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import sidecar.settingsui.PluginSettingsUiSession
import sidecar.settingsui.SettingsUiInput
import java.io.ByteArrayOutputStream
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.zip.Inflater

class PluginSettingsUiSessionTest {

    private class MemoryPrefStore : PrefStore {
        val writes = ConcurrentHashMap<String, String>()
        override fun read(storageKey: String): String? = writes[storageKey]
        override fun write(storageKey: String, json: String) { writes[storageKey] = json }
        override fun remove(storageKey: String) { writes.remove(storageKey) }
    }

    private var activeSession: PluginSettingsUiSession? = null

    @AfterEach
    fun tearDown() {
        activeSession?.shutdown()
        activeSession = null
        DesktopDataStore.rawKeyCache.keys
            .filter { it.startsWith("TestComposePlugin_") || it.startsWith("TestViewPlugin_") }
            .forEach { DesktopDataStore.rawKeyCache.remove(it) }
    }

    @Test
    fun composePluginRendersHandlesClickPersistsPrefsAndSelfDismisses() {
        val store = MemoryPrefStore()
        val session = PluginSettingsUiSession(prefStore = store).also { activeSession = it }
        val plugin = object : Plugin() {
            override fun load(context: Context) {}
        }.apply {
            openSettings = { ctx ->
                val dialog = object : DialogFragment() {
                    override fun onCreateView(
                        inflater: LayoutInflater,
                        container: ViewGroup?,
                        savedInstanceState: Bundle?,
                    ): View = ComposeView(ctx).apply {
                        setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnViewTreeLifecycleDestroyed)
                        setContent {
                            val localCtx = LocalContext.current
                            Box(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .background(Color(0xFF224488))
                                    .clickable {
                                        DesktopDataStore.rawKeyCache["TestComposePlugin_enabled"] = "true"
                                        localCtx.startActivity(
                                            Intent(Intent.ACTION_VIEW, Uri.parse("https://example.test/auth")),
                                        )
                                        dismiss()
                                    },
                            ) {
                                Text("Save Settings", color = Color.White)
                            }
                        }
                    }
                }
                dialog.show(null as androidx.fragment.app.FragmentManager?, "TestCompose")
            }
        }

        val opened = session.open(plugin, "TestComposePlugin", 320, 240, 1.0f)
        assertTrue(opened.open)
        assertEquals("compose", opened.mode)
        assertNotNull(opened.frame)
        val rgba = inflateFrame(opened.frame!!.zlibRgbaBase64)
        assertEquals(320 * 240 * 4, rgba.size)
        // Verify non-black pixels from Color(0xFF224488)
        assertTrue(rgba.any { it != 0.toByte() })

        // Click in the center of the full-size clickable Box
        session.input(opened.sessionId, SettingsUiInput(kind = "pointer_down", x = 160f, y = 120f))
        val afterClick = session.input(opened.sessionId, SettingsUiInput(kind = "pointer_up", x = 160f, y = 120f))
        assertFalse(afterClick.open, "dismiss() inside Compose click must close the session")
        assertTrue(afterClick.dirty, "Preference write must mark session dirty")
        assertEquals("true", store.writes["TestComposePlugin_enabled"])
        assertEquals("https://example.test/auth", afterClick.externalUrl)
    }

    @Test
    fun androidViewPluginRendersViaShadowUiAndClosesCleanly() {
        val store = MemoryPrefStore()
        val session = PluginSettingsUiSession(prefStore = store).also { activeSession = it }
        val plugin = object : Plugin() {
            override fun load(context: Context) {}
        }.apply {
            openSettings = { ctx ->
                val root = LinearLayout(ctx).apply {
                    addView(TextView(ctx).apply { text = "Provider Options" })
                    addView(Switch(ctx).apply { text = "Fast mode"; isChecked = true })
                }
                AlertDialog.Builder(ctx)
                    .setTitle("SampleCine Settings")
                    .setView(root)
                    .setPositiveButton("Save", null)
                    .show()
            }
        }

        val opened = session.open(plugin, "TestViewPlugin", 400, 320, 1.0f)
        assertTrue(opened.open)
        assertEquals("views", opened.mode)
        assertNotNull(opened.frame)
        assertEquals(400 * 320 * 4, inflateFrame(opened.frame!!.zlibRgbaBase64).size)

        val closed = session.close(opened.sessionId)
        assertFalse(closed.open)
        assertFalse(closed.dirty)
    }

    @Test
    fun pluginWithoutOpenSettingsReturnsModeNoneWithoutFrame() {
        val session = PluginSettingsUiSession(prefStore = MemoryPrefStore()).also { activeSession = it }
        val plugin = object : Plugin() {
            override fun load(context: Context) {}
        }
        val reply = session.open(plugin, "EmptyPlugin", 400, 400, 1.0f)
        assertEquals("none", reply.mode)
        assertFalse(reply.open)
        assertNull(reply.frame)
    }

    @Test
    fun loggedParamsRedactsTypedAndPastedText() {
        val node = replyMapper.readTree(
            """{"sessionId":"ui-1","kind":"paste","text":"super-secret-api-token-12345"}""",
        )
        val logged = loggedParams("input_plugin_settings_ui", node)
        assertFalse(logged.contains("super-secret"), "Secret text must never appear in debug logs: $logged")
        assertTrue(logged.contains("kind=paste"))
        assertTrue(logged.contains("textLen=28"))
    }

    private fun inflateFrame(base64: String): ByteArray {
        val compressed = Base64.getDecoder().decode(base64)
        val inflater = Inflater()
        try {
            inflater.setInput(compressed)
            val out = ByteArrayOutputStream()
            val buf = ByteArray(16 * 1024)
            while (!inflater.finished()) {
                val n = inflater.inflate(buf)
                if (n > 0) out.write(buf, 0, n) else break
            }
            return out.toByteArray()
        } finally {
            inflater.end()
        }
    }
}
