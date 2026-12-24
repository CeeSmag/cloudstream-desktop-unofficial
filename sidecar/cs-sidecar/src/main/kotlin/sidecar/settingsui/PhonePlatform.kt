package sidecar.settingsui

import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.InputModeManager
import androidx.compose.ui.platform.PlatformContext
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi

/**
 * What Compose content is told about the device: a phone, where a tap leaves no focus behind until
 * the viewer moves with the keyboard. Android's views are told the same (`ShadowUi.touchMode`).
 */
@OptIn(InternalComposeUiApi::class)
internal object PhonePlatform : PlatformContext.Empty() {
    override val inputModeManager = object : InputModeManager {
        override val inputMode: InputMode get() = if (ShadowUi.touchMode) InputMode.Touch else InputMode.Keyboard

        @ExperimentalComposeUiApi
        override fun requestInputMode(inputMode: InputMode): Boolean {
            ShadowUi.touchMode = inputMode == InputMode.Touch
            return true
        }
    }
}
