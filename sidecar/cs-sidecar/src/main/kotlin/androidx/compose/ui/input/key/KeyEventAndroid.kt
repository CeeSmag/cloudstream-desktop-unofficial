@file:JvmName("KeyEvent_androidKt")

package androidx.compose.ui.input.key

import androidx.compose.ui.InternalComposeUiApi
import android.view.KeyEvent as AndroidKey

// Android's build of Compose has these for its own key events; the names are the ones its compiler made.

@JvmName("getKey-ZmokQxo")
fun androidKey(event: AndroidKey): Long = AndroidKeyEvents.keyOf(event.keyCode).keyCode

@OptIn(InternalComposeUiApi::class)
@JvmName("getType-ZmokQxo")
fun androidType(event: AndroidKey): Int = when (event.action) {
    AndroidKey.ACTION_UP -> UP
    AndroidKey.ACTION_DOWN -> DOWN
    else -> UNKNOWN
}

@JvmName("getUtf16CodePoint-ZmokQxo")
fun androidCodePoint(event: AndroidKey): Int = event.unicodeChar

@JvmName("isAltPressed-ZmokQxo")
fun androidAlt(event: AndroidKey): Boolean = event.isAltPressed

@JvmName("isCtrlPressed-ZmokQxo")
fun androidCtrl(event: AndroidKey): Boolean = event.isCtrlPressed

@JvmName("isShiftPressed-ZmokQxo")
fun androidShift(event: AndroidKey): Boolean = event.isShiftPressed

@JvmName("isMetaPressed-ZmokQxo")
fun androidMeta(event: AndroidKey): Boolean = event.isMetaPressed

/** `KeyEventType`'s own numbers; it keeps them to itself. */
private const val UNKNOWN = 0
private const val UP = 1
private const val DOWN = 2
