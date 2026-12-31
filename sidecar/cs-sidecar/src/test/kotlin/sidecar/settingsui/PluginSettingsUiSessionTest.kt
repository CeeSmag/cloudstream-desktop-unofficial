package sidecar.settingsui

import android.app.AlertDialog
import android.app.Dialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.view.View
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.Switch
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalContext
import com.lagradost.cloudstream3.CommonActivity
import com.lagradost.common.storage.DesktopDataStore
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Test
import sidecar.loggedParams
import sidecar.replyMapper
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Plugin settings as a viewer uses them, from the first window to what is saved at the end. */
class PluginSettingsUiSessionTest {
    private var opened: OpenSettings? = null

    @AfterEach
    fun tearDown() {
        opened?.close()
    }

    private fun open(firstWindowMillis: Long = 8_000L, settings: (Context) -> Unit) = opening(firstWindowMillis, settings).untilShown()

    private fun opening(firstWindowMillis: Long = 8_000L, settings: (Context) -> Unit) =
        OpenSettings(settings, firstWindowMillis).also { opened = it }

    /** A window as large as the screen in one colour, which does [clicked] when it is clicked. */
    private fun fullWindow(context: Context, color: Int, clicked: (Dialog) -> Unit = {}): Dialog = Dialog(context).apply {
        val view = View(context)
        view.setBackgroundColor(color)
        view.setOnClickListener { clicked(this) }
        setContentView(view, FrameLayout.LayoutParams(OpenSettings.WIDTH, OpenSettings.HEIGHT))
        show()
    }

    private fun OpenSettings.clickMiddle() = click(OpenSettings.WIDTH / 2f, OpenSettings.HEIGHT / 2f)

    @Test
    fun composeSettingsAreDrawnClickedSavedAndClosed() {
        val settings = open { context ->
            val dialog = Dialog(context)
            val view = ComposeView(context)
            view.setContent {
                val inside = LocalContext.current
                Box(
                    Modifier.fillMaxSize().background(Color(0xFF224488)).clickable {
                        DesktopDataStore.rawKeyCache["ExampleTube_enabled"] = "true"
                        inside.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://example.test/auth")))
                        dialog.dismiss()
                    },
                )
            }
            dialog.setContentView(view, FrameLayout.LayoutParams(300, 200))
            dialog.show()
        }
        assertTrue(settings.last.open)
        assertEquals("compose", settings.last.mode)
        val picture = assertNotNull(settings.picture)
        assertEquals(0xFF224488.toInt(), picture.colorAt(OpenSettings.WIDTH / 2, OpenSettings.HEIGHT / 2))

        settings.clickMiddle()
        val closed = settings.until { !it.open }
        assertFalse(closed.open, "the window closed itself")
        assertTrue(closed.dirty, "a setting was changed")
        assertEquals("true", settings.store.writes["ExampleTube_enabled"])
        assertEquals("https://example.test/auth", closed.externalUrl)
    }

    @Test
    fun onlyThePartWithWindowsIsSentAndTheRestIsSaidToBeDarkened() {
        val settings = open { context ->
            val column = LinearLayout(context).apply { addView(Switch(context).apply { text = "Fast mode"; isChecked = true }) }
            AlertDialog.Builder(context).setTitle("Settings").setView(column).setPositiveButton("Save", null).show()
        }
        val picture = assertNotNull(settings.picture)
        assertEquals("views", settings.last.mode)
        assertEquals(OpenSettings.WIDTH to OpenSettings.HEIGHT, settings.last.screenWidth to settings.last.screenHeight)
        assertTrue(picture.x > 0 && picture.y > 0, "the window has a margin: ${picture.x}, ${picture.y}")
        assertTrue(picture.x + picture.width < OpenSettings.WIDTH && picture.y + picture.height < OpenSettings.HEIGHT)
        assertTrue(settings.last.backdrop in 0.3f..0.9f, "darkened by ${settings.last.backdrop}")

        val closed = settings.session.close(settings.last.sessionId)
        assertFalse(closed.open)
        assertFalse(closed.dirty, "nothing was changed")
    }

    @Test
    fun aWindowThatComesLateIsWaitedForAndOneAfterAnotherStaysOneVisit() {
        val main = Handler(Looper.getMainLooper())
        val settings = opening { context ->
            main.postDelayed({
                fullWindow(context, 0xFF110000.toInt()) { first ->
                    first.dismiss()
                    main.postDelayed({ fullWindow(context, 0xFF002200.toInt()) }, 300)
                }
            }, 1_800)
        }
        assertEquals("waiting", settings.last.mode)
        assertTrue(settings.last.open)
        settings.until { it.frame != null }
        assertEquals(0xFF110000.toInt(), settings.picture?.colorAt(200, 160))
        settings.clickMiddle()
        settings.until { it.frame != null || !it.open }
        assertTrue(settings.last.open, "the second window belongs to the same visit")
        assertEquals(0xFF002200.toInt(), settings.picture?.colorAt(200, 160))
    }

    @Test
    fun settingsThatShowNothingEndWithWhatTheySaid() {
        val nothing = open(firstWindowMillis = 0) { }
        assertFalse(nothing.last.open)
        assertEquals("none", nothing.last.mode)
        nothing.close()

        val message = open { context -> Toast.makeText(context, "Log in first", Toast.LENGTH_SHORT).show() }
        message.until { !it.open }
        assertEquals("Log in first", message.last.toast)
        message.close()

        val broken = open { error("a plugin's mistake") }
        assertFalse(broken.last.open, "an error ends the visit at once")

        val plain = PluginSettingsUiSession(prefStore = MemoryPrefStore())
        val none = plain.open(pluginWith { }.apply { openSettings = null }, "Plain", 400, 400, 1f)
        assertEquals("none", none.mode)
        assertNull(none.frame)
    }

    @Test
    fun typedPastedAndErasedTextReachesAnAndroidField() {
        lateinit var field: EditText
        val settings = open { context ->
            field = EditText(context)
            AlertDialog.Builder(context).setView(field).show()
            field.requestFocus()
        }
        settings.send(SettingsUiInput(kind = "text", text = "tokén😀"))
        settings.send(SettingsUiInput(kind = "key_down", key = "backspace"))
        settings.send(SettingsUiInput(kind = "paste", text = "-1234"))
        settings.settle()
        assertEquals("tokén-1234", field.text.toString())
    }

    @Test
    fun typedAndPastedTextReachesAComposeField() {
        val typed = mutableStateOf("")
        val settings = open { context ->
            val view = ComposeView(context)
            view.setContent { BasicTextField(typed.value, { typed.value = it }, Modifier.fillMaxSize()) }
            Dialog(context).apply { setContentView(view, FrameLayout.LayoutParams(300, 200)); show() }
        }
        settings.clickMiddle()
        settings.settle()
        settings.send(SettingsUiInput(kind = "text", text = "abc"))
        settings.send(SettingsUiInput(kind = "paste", text = " pasted"))
        // Compose hands keys the text of its last picture: they come once the viewer sees what was pasted.
        settings.settle()
        assertEquals("abc pasted", typed.value)
        assertFalse(settings.hasAskedForClipboard, "a text field looks at the clipboard by itself")

        settings.send(SettingsUiInput(kind = "key_down", key = "a", ctrl = true))
        settings.send(SettingsUiInput(kind = "key_down", key = "c", ctrl = true))
        assertEquals("abc pasted", settings.until { it.copied != null }.copied)
    }

    @Test
    fun aPasteButtonAsksForTheClipboardAndIsPressedAgainWithIt() {
        val read = ArrayList<String?>()
        val settings = open { context ->
            val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            clipboard.primaryClip
            fullWindow(context, 0xFF101010.toInt()) {
                read += clipboard.primaryClip?.getItemAt(0)?.text?.toString()
                clipboard.setPrimaryClip(ClipData.newPlainText("copy", "from the plugin"))
            }
        }
        assertFalse(settings.hasAskedForClipboard, "a plugin that looks by itself is not asked for")
        settings.clickMiddle()
        settings.until { it.wantsClipboard }
        assertTrue(settings.last.wantsClipboard)
        assertFalse(settings.poll().wantsClipboard, "it is asked once")

        settings.send(SettingsUiInput(kind = "clipboard", text = "from the viewer"))
        settings.until { it.copied != null }
        assertEquals("from the plugin", settings.last.copied)
        assertEquals(listOf(null, "from the viewer"), read)
    }

    @Test
    fun aWishToRestartEndsTheVisitAndIsPassedOn() {
        val settings = open { context ->
            fullWindow(context, 0xFF101010.toInt()) {
                DesktopDataStore.rawKeyCache["ExampleTube_mode"] = "fast"
                val start = context.packageManager.getLaunchIntentForPackage(context.packageName)
                context.startActivity(Intent.makeRestartActivityTask(start?.component))
            }
        }
        settings.clickMiddle()
        val closed = settings.until { !it.open }
        assertTrue(closed.restart && closed.dirty)
        assertEquals("fast", settings.store.writes["ExampleTube_mode"])
    }

    @Test
    fun aResizedWindowDrawsTheWholeScreenAgain() {
        val settings = open { context ->
            Dialog(context).apply {
                setContentView(View(context).apply { setBackgroundColor(0xFF336699.toInt()) }, FrameLayout.LayoutParams(-1, -1))
                window?.setLayout(-1, -1)
                show()
            }
        }
        settings.send(SettingsUiInput(kind = "resize", width = 380, height = 500, scale = 1f))
        settings.until { it.screenHeight == 500 && it.frame != null }
        // Android keeps 16 dp free around a dialog, however large it wants to be.
        assertEquals(380 - 32 to 500 - 32, settings.picture?.let { it.width to it.height })
    }

    /** A plugin that is busy makes the picture late; the viewer's clicks wait for it and are not lost. */
    @Test
    fun clicksDuringABusyMomentAreNotLostAndDoNotHoldUpTheApp() {
        val mayGoOn = CountDownLatch(1)
        var clicks = 0
        val settings = open { context ->
            fullWindow(context, 0xFF101010.toInt()) {
                if (clicks++ == 0) mayGoOn.await(10, TimeUnit.SECONDS)
            }
        }
        val before = System.nanoTime()
        settings.clickMiddle()
        settings.clickMiddle()
        val waited = (System.nanoTime() - before) / 1_000_000
        assertTrue(waited < 3_000, "the app waited $waited ms")
        assertEquals("waiting", settings.last.mode)
        mayGoOn.countDown()
        settings.until { clicks == 2 }
        assertEquals(2, clicks)
        assertTrue(settings.last.open)
    }

    @Test
    fun anAnswerThatWasReadyTooLateIsGivenNextTime() {
        val settings = open { context ->
            fullWindow(context, 0xFF101010.toInt()) {
                Thread.sleep(700)
                // The way CloudStream's own helper shows a message.
                CommonActivity.showToast("Saved")
            }
        }
        settings.send(SettingsUiInput(kind = "pointer_down", x = 200f, y = 160f))
        settings.settle()
        settings.send(SettingsUiInput(kind = "pointer_up", x = 200f, y = 160f))
        assertEquals("waiting", settings.last.mode)
        settings.until { it.toast != null }
        assertEquals("Saved", settings.last.toast)
    }

    @Test
    fun openingAnotherPluginEndsTheFirstVisitAndSavesIt() {
        val settings = open { context ->
            DesktopDataStore.rawKeyCache["ExampleTube_first"] = "1"
            fullWindow(context, 0xFF101010.toInt())
        }
        val firstId = settings.last.sessionId
        val second = settings.session.open(
            pluginWith { context -> AlertDialog.Builder(context).setMessage("Second").show() }, "SampleCine", 400, 320, 1f,
        )
        settings.settle()
        assertNotEquals(firstId, second.sessionId)
        assertTrue(second.open)
        assertFalse(settings.session.poll(firstId).open)
        assertEquals("1", settings.store.writes["ExampleTube_first"])
    }

    @Test
    fun loggedParamsRedactsTypedAndPastedText() {
        for (kind in listOf("paste", "text", "clipboard")) {
            val node = replyMapper.readTree("""{"sessionId":"ui-1","kind":"$kind","text":"super-secret-api-token-12345"}""")
            val logged = loggedParams("input_plugin_settings_ui", node)
            assertFalse(logged.contains("super-secret"), "Secret text must never appear in debug logs: $logged")
            assertTrue(logged.contains("kind=$kind"))
            assertTrue(logged.contains("textLen=28"))
        }
    }
}
