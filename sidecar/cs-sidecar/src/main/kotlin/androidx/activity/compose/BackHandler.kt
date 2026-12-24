@file:JvmName("BackHandlerKt")

package androidx.activity.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import sidecar.settingsui.BackHandlers

/** Desktop bridge for AndroidX's `BackHandler`: the newest enabled one gets Escape before its window does. */
@Composable
fun BackHandler(enabled: Boolean = true, onBack: () -> Unit) {
    val entry = remember { BackHandlers.Entry() }
    SideEffect {
        entry.enabled = enabled
        entry.onBack = onBack
    }
    DisposableEffect(entry) {
        BackHandlers.add(entry)
        onDispose { BackHandlers.remove(entry) }
    }
}
