package sidecar.settingsui

import android.content.ClipData
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.Clipboard
import androidx.compose.ui.platform.ClipboardManager
import androidx.compose.ui.text.AnnotatedString
import java.awt.datatransfer.DataFlavor
import java.awt.datatransfer.StringSelection
import java.awt.datatransfer.Transferable
import android.content.ClipboardManager as AndroidClipboard

/** The plugin's clipboard is the session's own, not the PC's: the app copies between them when the viewer asks. */
@Suppress("DEPRECATION")
internal object PluginClipboard : ClipboardManager {
    override fun getText(): AnnotatedString? = AndroidClipboard().text?.let { AnnotatedString(it.toString()) }

    override fun setText(annotatedString: AnnotatedString) = AndroidClipboard().setText(annotatedString.text)
}

/**
 * The same clipboard as Compose's own text fields use it, with the desktop's kind of entries. They
 * look at it to know whether "Paste" makes sense, so looking here never asks the viewer for their text.
 */
@OptIn(ExperimentalComposeUiApi::class)
internal object TextFieldClipboard : Clipboard {
    override val nativeClipboard: Any get() = this

    override suspend fun getClipEntry(): ClipEntry? =
        AndroidClipboard.textThere()?.let { ClipEntry(StringSelection(it.toString())) }

    override suspend fun setClipEntry(clipEntry: ClipEntry?) {
        val text = clipEntry?.nativeClipEntry?.let(::textOf) ?: return
        AndroidClipboard().setText(text)
    }

    private fun textOf(entry: Any): CharSequence? = when (entry) {
        is ClipData -> entry.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text
        is Transferable ->
            if (entry.isDataFlavorSupported(DataFlavor.stringFlavor)) entry.getTransferData(DataFlavor.stringFlavor) as? String else null
        else -> null
    }
}
