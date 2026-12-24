package sidecar.settingsui

import android.content.ClipboardManager
import android.widget.EditText
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.input.key.AndroidKeyEvents
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import com.lagradost.cloudstream3.desktop.shadowui.ShadowDialog
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi
import java.awt.Component
import android.view.KeyEvent as AndroidKey
import java.awt.event.KeyEvent as AwtKey

/** Brings the keyboard to the top window: to its Compose content first, and else to its views. */
@OptIn(InternalComposeUiApi::class)
internal class SettingsKeys(private val screen: SettingsScreen) {
    private val top: ShadowDialog? get() = ShadowUi.dialogs.value.lastOrNull()

    /** A view that is typed in has the keyboard before any Compose content beside it. */
    private fun viewsFirst(): Boolean = top?.window?.currentFocus is EditText

    fun key(input: SettingsUiInput, down: Boolean) {
        if (input.key == "escape") {
            if (down) back()
            return
        }
        val known = KEYS[input.key.lowercase()]
        val typed = input.text.takeIf { it.isNotEmpty() && !it[0].isISOControl() && !input.ctrl && !input.meta }
        if (input.key.lowercase() in MOVES) ShadowUi.touchMode = false
        if (viewsFirst()) {
            toViews(known, input, down, typed) || toCompose(known, input, down, typed)
        } else {
            toCompose(known, input, down, typed) || toViews(known, input, down, typed)
        }
    }

    private fun toCompose(known: Key?, input: SettingsUiInput, down: Boolean, typed: String?): Boolean {
        val handled = screen.key(composeEvent(known, input, down, typed, null))
        return if (down && typed != null && !handled) write(typed) else handled
    }

    /** Compose's text fields take letters only from this kind of event of the desktop. */
    private fun write(typed: String): Boolean {
        val event = AwtKey(nowhere, AwtKey.KEY_TYPED, System.currentTimeMillis(), 0, AwtKey.VK_UNDEFINED, typed[0])
        return screen.key(composeEvent(null, SettingsUiInput(kind = "text"), true, typed, event))
    }

    private fun composeEvent(known: Key?, input: SettingsUiInput, down: Boolean, typed: String?, native: Any?) = KeyEvent(
        key = known ?: Key.Unknown,
        type = if (down) KeyEventType.KeyDown else KeyEventType.KeyUp,
        codePoint = typed?.codePointAt(0) ?: 0,
        isCtrlPressed = input.ctrl,
        isMetaPressed = input.meta,
        isAltPressed = input.alt,
        isShiftPressed = input.shift,
        nativeEvent = native,
    )

    private fun toViews(known: Key?, input: SettingsUiInput, down: Boolean, typed: String?): Boolean {
        val owner = top?.platform ?: return false
        if (down && typed != null && owner.window.currentFocus?.onDesktopText(typed) == true) return true
        val code = AndroidKeyEvents.codeOf(known ?: return false)
        val action = if (down) AndroidKey.ACTION_DOWN else AndroidKey.ACTION_UP
        return owner.dispatchKeyEvent(AndroidKey(0L, 0L, action, code, 0, metaState(input)))
    }

    private fun metaState(input: SettingsUiInput): Int =
        (if (input.ctrl || input.meta) AndroidKey.META_CTRL_ON else 0) or
            (if (input.shift) AndroidKey.META_SHIFT_ON else 0) or
            (if (input.alt) AndroidKey.META_ALT_ON else 0)

    /** Android's Back: an open menu, then the content's own handler, then the window. */
    fun back() {
        val menu = screen.key(KeyEvent(key = Key.Escape, type = KeyEventType.KeyDown))
        screen.key(KeyEvent(key = Key.Escape, type = KeyEventType.KeyUp))
        if (!menu && !BackHandlers.goBack()) top?.back()
    }

    fun text(typed: String) {
        typed.replace("\r\n", "\n").codePoints().forEach { letter ->
            val key = if (letter == '\n'.code) "enter" else ""
            key(SettingsUiInput(kind = "key_down", key = key, text = Character.toString(letter)), down = true)
            key(SettingsUiInput(kind = "key_up", key = key), down = false)
        }
    }

    /** The viewer pastes: from now on the plugin may read this text, as from Android's clipboard. */
    fun paste(text: String) {
        if (text.isEmpty()) return
        ClipboardManager.setHostInjectedText(text)
        val pasted = viewsFirst() && top?.window?.currentFocus?.onDesktopText(text) == true
        if (!pasted) {
            screen.key(KeyEvent(key = Key.V, type = KeyEventType.KeyDown, isCtrlPressed = true))
            screen.key(KeyEvent(key = Key.V, type = KeyEventType.KeyUp, isCtrlPressed = true))
        }
    }

    private companion object {
        /** An event of the desktop must come from somewhere; this is never shown. */
        val nowhere = object : Component() {}

        /** The keys that move the focus, which then shows where it is. */
        val MOVES = setOf("tab", "left", "right", "up", "down")

        val KEYS: Map<String, Key> = mapOf(
            "backspace" to Key.Backspace, "delete" to Key.Delete, "enter" to Key.Enter, "return" to Key.Enter,
            "tab" to Key.Tab, "left" to Key.DirectionLeft, "right" to Key.DirectionRight,
            "up" to Key.DirectionUp, "down" to Key.DirectionDown, "home" to Key.MoveHome, "end" to Key.MoveEnd,
            "pageup" to Key.PageUp, "pagedown" to Key.PageDown, "space" to Key.Spacebar,
            "a" to Key.A, "c" to Key.C, "v" to Key.V, "x" to Key.X, "z" to Key.Z,
        )
    }
}
