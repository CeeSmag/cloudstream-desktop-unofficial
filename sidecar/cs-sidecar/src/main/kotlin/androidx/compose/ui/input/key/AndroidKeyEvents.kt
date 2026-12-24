package androidx.compose.ui.input.key

import androidx.compose.ui.InternalComposeUiApi
import android.view.KeyEvent as AndroidKey

/**
 * Turns Compose's desktop key events into Android's and back. On Android a Compose key event holds an
 * `android.view.KeyEvent`, and plugins read that; `ComposeKeyCalls` (plugin runtime) leads those calls here.
 */
@OptIn(InternalComposeUiApi::class)
object AndroidKeyEvents {
    private val codes: Map<Key, Int> = mapOf(
        Key.Backspace to AndroidKey.KEYCODE_DEL,
        Key.Delete to AndroidKey.KEYCODE_FORWARD_DEL,
        Key.Enter to AndroidKey.KEYCODE_ENTER,
        Key.NumPadEnter to AndroidKey.KEYCODE_NUMPAD_ENTER,
        Key.Tab to AndroidKey.KEYCODE_TAB,
        Key.Escape to AndroidKey.KEYCODE_ESCAPE,
        Key.DirectionLeft to AndroidKey.KEYCODE_DPAD_LEFT,
        Key.DirectionRight to AndroidKey.KEYCODE_DPAD_RIGHT,
        Key.DirectionUp to AndroidKey.KEYCODE_DPAD_UP,
        Key.DirectionDown to AndroidKey.KEYCODE_DPAD_DOWN,
        Key.DirectionCenter to AndroidKey.KEYCODE_DPAD_CENTER,
        Key.MoveHome to AndroidKey.KEYCODE_MOVE_HOME,
        Key.MoveEnd to AndroidKey.KEYCODE_MOVE_END,
        Key.PageUp to AndroidKey.KEYCODE_PAGE_UP,
        Key.PageDown to AndroidKey.KEYCODE_PAGE_DOWN,
        Key.Spacebar to AndroidKey.KEYCODE_SPACE,
        Key.A to AndroidKey.KEYCODE_A,
        Key.C to AndroidKey.KEYCODE_C,
        Key.V to AndroidKey.KEYCODE_V,
        Key.X to AndroidKey.KEYCODE_X,
        Key.Z to AndroidKey.KEYCODE_Z,
    )

    fun codeOf(key: Key): Int = codes[key] ?: AndroidKey.KEYCODE_UNKNOWN

    fun keyOf(code: Int): Key = codes.entries.firstOrNull { it.value == code }?.key ?: Key.Unknown

    /** What `KeyEvent.nativeKeyEvent` gives on Android; [boxed] is a [KeyEvent], as an object. */
    @JvmStatic
    fun unbox(boxed: Any): AndroidKey {
        val event = boxed as KeyEvent
        val action = if (event.type == KeyEventType.KeyUp) AndroidKey.ACTION_UP else AndroidKey.ACTION_DOWN
        val held = (if (event.isCtrlPressed) AndroidKey.META_CTRL_ON else 0) or
            (if (event.isShiftPressed) AndroidKey.META_SHIFT_ON else 0) or
            (if (event.isAltPressed) AndroidKey.META_ALT_ON else 0)
        return AndroidKey(0L, 0L, action, codeOf(event.key), 0, held)
    }

    /** `KeyEvent(nativeKeyEvent)` of Android, as an object. */
    @JvmStatic
    fun box(event: AndroidKey): Any = KeyEvent(
        key = keyOf(event.keyCode),
        type = if (event.action == AndroidKey.ACTION_UP) KeyEventType.KeyUp else KeyEventType.KeyDown,
        isCtrlPressed = event.isCtrlPressed,
        isAltPressed = event.isAltPressed,
        isShiftPressed = event.isShiftPressed,
    )
}
