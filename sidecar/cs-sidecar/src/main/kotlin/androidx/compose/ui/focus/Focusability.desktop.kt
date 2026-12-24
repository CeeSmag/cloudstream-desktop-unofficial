@file:JvmName("Focusability_desktopKt")

package androidx.compose.ui.focus

import androidx.compose.ui.input.InputMode
import androidx.compose.ui.node.CompositionLocalConsumerModifierNode
import androidx.compose.ui.node.currentValueOf
import androidx.compose.ui.platform.LocalInputModeManager

/**
 * Takes the place of Compose's own desktop answer, which is always yes: a clicked button keeps the
 * focus there, and plugins draw a border around what has it. On Android, for which they are made, a
 * tap leaves no focus behind. The runtime's own jar comes first on the class path; if it ever does
 * not, only that border comes back.
 */
fun CompositionLocalConsumerModifierNode.systemDefinedCanFocus(): Boolean =
    currentValueOf(LocalInputModeManager).inputMode != InputMode.Touch
