package android.content

import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Test
import java.util.function.Consumer
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull

class ClipboardManagerTest {
    private val clipboard = ClipboardManager()
    private val copied = ArrayList<String>()
    private var asked = 0

    init {
        ClipboardManager.setHostInjectedText(null)
        ClipboardManager.copyListener = Consumer { copied += it }
        ClipboardManager.wantedListener = Runnable { asked++ }
    }

    @AfterEach
    fun tearDown() {
        ClipboardManager.copyListener = null
        ClipboardManager.wantedListener = null
        ClipboardManager.setHostInjectedText(null)
    }

    @Test
    fun `a plugin that looks at an empty clipboard learns nothing, and the app is told`() {
        assertFalse(clipboard.hasPrimaryClip())
        assertNull(clipboard.primaryClip)
        assertNull(clipboard.text)
        assertEquals(3, asked)
        assertNull(ClipboardManager.textThere())
        assertEquals(3, asked, "a look of the app itself is not the plugin's")
    }

    @Test
    fun `text the viewer hands over is there without being reported as copied`() {
        ClipboardManager.setHostInjectedText("token")
        assertEquals("token", clipboard.primaryClip?.getItemAt(0)?.text)
        assertEquals("token", clipboard.text)
        assertEquals(0, asked)
        assertEquals(emptyList(), copied)
    }

    @Test
    fun `what the plugin copies goes to the app and stays readable for it`() {
        clipboard.setPrimaryClip(ClipData.newPlainText("backup", "data"))
        assertEquals(listOf("data"), copied)
        assertEquals("data", clipboard.text)
        clipboard.clearPrimaryClip()
        assertFalse(clipboard.hasText())
    }
}
