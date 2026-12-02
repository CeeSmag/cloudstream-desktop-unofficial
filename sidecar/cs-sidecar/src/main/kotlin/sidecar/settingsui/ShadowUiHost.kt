/*
 * Adapted from CS3-desktop-client-unofficial (GPL-3.0):
 *   desktop-app/src/main/kotlin/com/lagradost/cloudstream3/desktop/ui/screens/ShadowUiDialog.kt
 *
 * Modifications for cs-sidecar offscreen rendering:
 * - Hosts BOTH Jetpack Compose `ComposeView` dialogs (rendered edge-to-edge with zero duplicate
 *   chrome) and classic Android View / AlertDialog / DialogFragment `ShadowUi` trees.
 * - Uses a dark CloudStream Material3 color scheme matching `ui_slint/ui/theme.slint`.
 * - Removes direct OS clipboard (`java.awt.Toolkit`) access; uses host-injected clipboard only.
 */
package sidecar.settingsui

import android.content.Context
import android.view.View
import android.view.ViewGroup
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ClipboardManager
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.lagradost.cloudstream3.desktop.shadowui.ShadowDialog
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi

private val CloudStreamDarkScheme = darkColorScheme(
    primary = Color(0xFF5B8CFF),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFF1D2C54),
    onPrimaryContainer = Color(0xFFDCE6FF),
    secondary = Color(0xFF7B9DFF),
    onSecondary = Color(0xFF0A1020),
    background = Color(0xFF0D0F17),
    onBackground = Color(0xFFF0F3FA),
    surface = Color(0xFF121521),
    onSurface = Color(0xFFF0F3FA),
    surfaceVariant = Color(0xFF1C2133),
    onSurfaceVariant = Color(0xFFA0A9C2),
    outline = Color(0xFF2B324A),
    outlineVariant = Color(0xFF23293E),
    error = Color(0xFFFF6B7A),
    onError = Color(0xFF2B0008),
)

/** Sandboxed Compose clipboard backed solely by text explicitly pushed by the trusted Rust host. */
@Suppress("DEPRECATION")
internal class HostBackedClipboard : ClipboardManager {
    @Volatile
    private var current: AnnotatedString? = null

    fun injectFromHost(text: String) {
        current = AnnotatedString(text)
    }

    fun clear() {
        current = null
    }

    override fun getText(): AnnotatedString? = current

    override fun setText(annotatedString: AnnotatedString) {
        current = annotatedString
    }
}

/** Finds a plugin-authored [ComposeView] at the root of a [ShadowDialog], if present. */
internal fun findRootComposeView(view: View?): ComposeView? {
    if (view == null) return null
    if (view is ComposeView) return view
    if (view is ViewGroup && view.childCount == 1) {
        return findRootComposeView(view.getChildAt(0))
    }
    return null
}

/** Root Compose host rendered inside the offscreen `ImageComposeScene`. */
@Suppress("DEPRECATION")
@Composable
internal fun SettingsSceneRoot(
    pluginContext: Context,
    clipboard: HostBackedClipboard,
) {
    val dialogs by ShadowUi.dialogs.collectAsState()
    val version by ShadowUi.version.collectAsState()

    CompositionLocalProvider(
        LocalContext provides pluginContext,
        LocalClipboardManager provides clipboard,
    ) {
        MaterialTheme(colorScheme = CloudStreamDarkScheme) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color(0xFF10131E)),
            ) {
                dialogs.lastOrNull()?.let { shadow ->
                    key(shadow.id) {
                        RenderShadowDialog(shadow, version)
                    }
                }
            }
        }
    }
}

@Composable
private fun RenderShadowDialog(shadow: ShadowDialog, version: Int) {
    // Keep `version` read so recomposition fires whenever an Android View mutates in place.
    @Suppress("UNUSED_VARIABLE")
    val tick = version

    val contentView = when (val p = shadow.platform) {
        is android.app.Dialog -> p.contentView ?: shadow.view
        else -> shadow.view
    }
    val composeView = findRootComposeView(contentView)
    if (composeView != null) {
        Box(modifier = Modifier.fillMaxSize()) {
            composeView.content?.invoke()
        }
        return
    }

    when (val platform = shadow.platform) {
        is androidx.fragment.app.Fragment -> FragmentDialogBody(shadow, platform)
        is android.app.Dialog -> PlatformDialogBody(shadow, platform, contentView)
        else -> FallbackViewBody(shadow)
    }
}

internal fun dismissShadowDialog(shadow: ShadowDialog) {
    val platform = shadow.platform
    ShadowUi.dispatch("dialog-dismiss") {
        when (platform) {
            is android.app.Dialog -> platform.cancel()
            is androidx.fragment.app.DialogFragment -> platform.dismiss()
            is androidx.fragment.app.Fragment -> {
                platform.onDestroyView()
                platform.onDestroy()
            }
        }
        ShadowUi.pop(platform)
        ShadowUi.pop(shadow)
    }
}

@Composable
private fun FragmentDialogBody(shadow: ShadowDialog, fragment: androidx.fragment.app.Fragment) {
    Column(Modifier.fillMaxSize()) {
        DialogHeaderBar(
            title = shadow.fragmentTag ?: "Settings",
            onClose = { dismissShadowDialog(shadow) },
        )
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .padding(horizontal = 18.dp, vertical = 14.dp),
        ) {
            shadow.view?.let { root ->
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState()),
                ) {
                    ShadowNode(root, 1)
                }
            }
        }
    }
}

@Composable
private fun FallbackViewBody(shadow: ShadowDialog) {
    Column(Modifier.fillMaxSize()) {
        DialogHeaderBar(
            title = shadow.fragmentTag ?: "Settings",
            onClose = { dismissShadowDialog(shadow) },
        )
        shadow.view?.let { root ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(18.dp)
                    .verticalScroll(rememberScrollState()),
            ) {
                ShadowNode(root, 1)
            }
        }
    }
}

@Composable
private fun DialogHeaderBar(title: String, onClose: () -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f))
            .padding(horizontal = 20.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            text = title,
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.Bold,
            color = MaterialTheme.colorScheme.onSurface,
        )
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .size(28.dp)
                .clip(RoundedCornerShape(8.dp))
                .background(MaterialTheme.colorScheme.surfaceVariant)
                .clickable(onClick = onClose),
        ) {
            Text(
                text = "✕",
                fontSize = 13.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun PlatformDialogBody(
    shadow: ShadowDialog,
    dialog: android.app.Dialog,
    view: View?,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(20.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            dialog.title?.let {
                Text(
                    text = it.toString(),
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurface,
                )
            } ?: Spacer(Modifier.width(1.dp))

            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier
                    .size(28.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant)
                    .clickable { dismissShadowDialog(shadow) },
            ) {
                Text("✕", fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }

        dialog.message?.let {
            Text(
                text = it.toString(),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                lineHeight = 20.sp,
                modifier = Modifier.padding(bottom = 12.dp),
            )
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState()),
            ) {
                view?.let { ShadowNode(it, 1) }
                DialogChoiceList(dialog)
            }
        }

        ShadowDialogButtons(
            positiveText = dialog.positiveText,
            negativeText = dialog.negativeText,
            neutralText = dialog.neutralText,
            onPositive = {
                ShadowUi.dispatch("dialog-positive") {
                    dialog.positiveListener?.onClick(dialog, -1)
                    dialog.dismiss()
                }
            },
            onNegative = {
                ShadowUi.dispatch("dialog-negative") {
                    dialog.negativeListener?.onClick(dialog, -2)
                    dialog.dismiss()
                }
            },
            onNeutral = {
                ShadowUi.dispatch("dialog-neutral") {
                    dialog.neutralListener?.onClick(dialog, -3)
                    dialog.dismiss()
                }
            },
        )
    }
}

@Composable
private fun DialogChoiceList(dialog: android.app.Dialog) {
    val items = dialog.items ?: return
    Column(modifier = Modifier.fillMaxWidth().padding(top = 8.dp)) {
        items.forEachIndexed { index, label ->
            val selected = dialog.checkedItem == index
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .clickable {
                        ShadowUi.dispatch("dialog-item") {
                            if (dialog.isSingleChoice) {
                                dialog.checkedItem = index
                                dialog.itemsListener?.onClick(dialog, index)
                            } else if (dialog.isMultiChoice) {
                                val next = dialog.checkedItems?.getOrNull(index)?.not() ?: true
                                dialog.checkedItems?.let { arr ->
                                    if (index in arr.indices) arr[index] = next
                                }
                                dialog.multiChoiceListener?.onClick(dialog, index, next)
                            } else {
                                dialog.itemsListener?.onClick(dialog, index)
                                dialog.dismiss()
                            }
                        }
                    }
                    .padding(vertical = 10.dp, horizontal = 12.dp),
            ) {
                if (dialog.isSingleChoice) {
                    RadioButton(selected = selected, onClick = null, modifier = Modifier.padding(end = 12.dp))
                } else if (dialog.isMultiChoice) {
                    Checkbox(
                        checked = dialog.checkedItems?.getOrNull(index) == true,
                        onCheckedChange = null,
                        modifier = Modifier.padding(end = 12.dp),
                    )
                }
                Text(
                    text = label.toString(),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurface,
                )
            }
        }
    }
}

@Composable
private fun ShadowDialogButtons(
    positiveText: CharSequence?,
    negativeText: CharSequence?,
    neutralText: CharSequence?,
    onPositive: () -> Unit,
    onNegative: () -> Unit,
    onNeutral: () -> Unit,
) {
    if (positiveText == null && negativeText == null && neutralText == null) return
    Row(
        modifier = Modifier.fillMaxWidth().padding(top = 14.dp),
        horizontalArrangement = Arrangement.End,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        neutralText?.let {
            TextButton(onClick = onNeutral) {
                Text(it.toString(), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Spacer(Modifier.width(8.dp))
        }
        negativeText?.let {
            OutlinedButton(onClick = onNegative, shape = RoundedCornerShape(10.dp)) {
                Text(it.toString(), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Spacer(Modifier.width(10.dp))
        }
        positiveText?.let {
            Button(
                onClick = onPositive,
                shape = RoundedCornerShape(10.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = MaterialTheme.colorScheme.primary,
                    contentColor = MaterialTheme.colorScheme.onPrimary,
                ),
            ) {
                Text(it.toString(), fontWeight = FontWeight.SemiBold)
            }
        }
    }
}
