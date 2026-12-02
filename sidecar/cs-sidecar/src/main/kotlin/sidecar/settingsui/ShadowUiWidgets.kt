/*
 * Adapted from CS3-desktop-client-unofficial (GPL-3.0):
 *   desktop-app/src/main/kotlin/com/lagradost/cloudstream3/desktop/ui/screens/ShadowUiDialog.kt
 *
 * Recursive Android View tree renderer for classic View-based CloudStream plugin settings dialogs.
 * Uses pure Compose primitives (no material-icons-extended dependency) and never reads the OS
 * clipboard directly.
 */
package sidecar.settingsui

import android.content.res.DesktopResourceRegistry
import android.view.View
import android.view.ViewGroup
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi

private const val MAX_TREE_DEPTH = 24
private val rawRefRegex = Regex("^@(\\d+)$")

private fun Int.pxToDp() = (this / 2f).coerceIn(0f, 48f).dp
private fun Int.toComposeColor() = Color(this)

private fun resolveText(raw: CharSequence?): String {
    if (raw == null) return ""
    val str = raw.toString()
    val match = rawRefRegex.matchEntire(str.trim())
    if (match != null) {
        val id = match.groupValues[1].toIntOrNull()
        if (id != null) {
            val resolved = DesktopResourceRegistry.getString(id)
            if (!resolved.isNullOrBlank()) return resolved
        }
    }
    return str
}

private fun isTransparentWrapper(group: ViewGroup): Boolean =
    group.childCount == 1 &&
        group.clickListener == null &&
        group.background == null &&
        group !is android.widget.ScrollView &&
        group !is androidx.recyclerview.widget.RecyclerView &&
        group !is android.widget.ListView &&
        group !is android.widget.RadioGroup

private data class DetectedToggleRow(
    val title: String,
    val subtitle: String?,
    val toggle: android.widget.CompoundButton,
)

private fun detectToggleRow(group: ViewGroup): DetectedToggleRow? {
    if (group is android.widget.ScrollView ||
        group is androidx.recyclerview.widget.RecyclerView ||
        group is android.widget.ListView
    ) {
        return null
    }
    val toggles = mutableListOf<android.widget.CompoundButton>()
    val texts = mutableListOf<String>()
    var hasOtherControls = false

    fun collect(v: View) {
        if (v.visibility == View.GONE || hasOtherControls) return
        when (v) {
            is android.widget.CompoundButton -> toggles.add(v)
            is android.widget.Button,
            is android.widget.EditText,
            is android.widget.Spinner,
            is android.widget.ProgressBar,
            -> hasOtherControls = true
            is android.widget.TextView -> {
                val t = resolveText(v.text).trim()
                if (t.isNotEmpty()) texts.add(t)
            }
            is ViewGroup -> {
                for (i in 0 until v.childCount) {
                    v.getChildAt(i)?.let(::collect)
                }
            }
        }
    }

    for (i in 0 until group.childCount) {
        group.getChildAt(i)?.let(::collect)
    }

    if (!hasOtherControls && toggles.size == 1 && texts.size in 1..2) {
        val toggle = toggles.first()
        val ownText = resolveText(toggle.text).trim()
        val title = ownText.ifEmpty { texts.first() }
        val subtitle = when {
            ownText.isNotEmpty() -> texts.firstOrNull()
            texts.size > 1 -> texts[1]
            else -> null
        }
        return DetectedToggleRow(title, subtitle, toggle)
    }
    return null
}

private fun isTappableTileGroup(group: ViewGroup): Boolean {
    if (group.clickListener == null) return false
    if (group is android.widget.AdapterView<*> ||
        group is androidx.recyclerview.widget.RecyclerView ||
        group is android.widget.ScrollView
    ) {
        return false
    }
    fun containsInputControls(v: View): Boolean {
        if (v.visibility == View.GONE) return false
        if (v is android.widget.EditText ||
            v is android.widget.Button ||
            v is android.widget.Spinner ||
            v is android.widget.CompoundButton
        ) {
            return true
        }
        if (v is ViewGroup) {
            for (i in 0 until v.childCount) {
                val child = v.getChildAt(i) ?: continue
                if (containsInputControls(child)) return true
            }
        }
        return false
    }
    return !containsInputControls(group)
}

@Composable
internal fun ShadowNode(view: View, depth: Int) {
    if (view.visibility == View.GONE || depth > MAX_TREE_DEPTH) return

    if (view is ComposeView) {
        view.content?.invoke()
        return
    }

    if (view is ViewGroup && isTransparentWrapper(view)) {
        view.getChildAt(0)?.let {
            ShadowNode(it, depth)
            return
        }
    }

    if (view is ViewGroup) {
        detectToggleRow(view)?.let { row ->
            SettingsToggleTile(row.title, row.subtitle, row.toggle)
            return
        }
        if (isTappableTileGroup(view)) {
            TappableContainerTile(view, depth)
            return
        }
    }

    val marginParams = view.layoutParams as? ViewGroup.MarginLayoutParams
    val verticalMargin = ((marginParams?.topMargin ?: 0) + (marginParams?.bottomMargin ?: 0)).pxToDp()
    val horizontalMargin = ((marginParams?.leftMargin ?: 0) + (marginParams?.rightMargin ?: 0)).pxToDp()

    Box(modifier = Modifier.padding(horizontal = horizontalMargin / 2, vertical = verticalMargin / 2)) {
        when (view) {
            is android.widget.Spinner -> SpinnerNode(view)
            is androidx.recyclerview.widget.RecyclerView -> RecyclerViewNode(view)
            is android.widget.ListView -> ListNode(view)
            is android.widget.ScrollView -> ScrollNode(view)
            is android.widget.LinearLayout -> LinearLayoutNode(view, depth)
            is android.widget.RadioGroup -> LinearLayoutNode(view, depth)
            is android.widget.RelativeLayout -> ViewGroupColumnNode(view, depth)
            is android.widget.EditText -> EditTextNode(view)
            is android.widget.Switch -> SwitchNode(view)
            is android.widget.CheckBox -> CheckBoxNode(view)
            is android.widget.RadioButton -> RadioButtonNode(view)
            is android.widget.Button -> ButtonNode(view)
            is android.widget.ImageButton -> IconButtonNode(view)
            is android.widget.ImageView -> Box(Modifier.size(36.dp))
            is android.widget.ProgressBar -> ProgressNode(view)
            is android.widget.TextView -> TextNode(view)
            is android.widget.Space -> Spacer(
                Modifier.height(((view.layoutParams?.height ?: 16) / 2f).dp.coerceAtLeast(4.dp)),
            )
            is ViewGroup -> ViewGroupColumnNode(view, depth)
            else -> PlainViewNode(view)
        }
    }
}

@Composable
private fun SettingsToggleTile(
    title: String,
    subtitle: String?,
    toggle: android.widget.CompoundButton,
) {
    val isChecked = toggle.isChecked
    val isEnabled = toggle.isEnabled
    val isSwitch = toggle is android.widget.Switch
    val isRadio = toggle is android.widget.RadioButton

    Surface(
        onClick = {
            if (isEnabled) ShadowUi.dispatch("toggle-row") { toggle.toggle() }
        },
        enabled = isEnabled,
        shape = RoundedCornerShape(10.dp),
        color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.35f),
        modifier = Modifier.fillMaxWidth().padding(vertical = 3.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (!isSwitch) {
                if (isRadio) {
                    RadioButton(selected = isChecked, onClick = null, enabled = isEnabled, modifier = Modifier.padding(end = 12.dp))
                } else {
                    Checkbox(checked = isChecked, onCheckedChange = null, enabled = isEnabled, modifier = Modifier.padding(end = 12.dp))
                }
            }
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.Center) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.Medium,
                    color = if (isEnabled) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.4f),
                )
                if (!subtitle.isNullOrBlank()) {
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 2.dp),
                    )
                }
            }
            if (isSwitch) {
                Switch(checked = isChecked, onCheckedChange = null, enabled = isEnabled, modifier = Modifier.padding(start = 12.dp))
            }
        }
    }
}

@Composable
private fun TappableContainerTile(group: ViewGroup, depth: Int) {
    Surface(
        onClick = { ShadowUi.dispatch("tile-click") { group.performClick() } },
        shape = RoundedCornerShape(10.dp),
        color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.4f),
        modifier = Modifier.fillMaxWidth().padding(vertical = 3.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Box(Modifier.weight(1f)) { ViewGroupColumnNode(group, depth + 1) }
            Text(
                text = "›",
                fontSize = 20.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 10.dp),
            )
        }
    }
}

@Composable
private fun LinearLayoutNode(layout: android.widget.LinearLayout, depth: Int) {
    if (layout.orientation == android.widget.LinearLayout.HORIZONTAL) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            layout.children.forEach { child ->
                val weight = (child.layoutParams as? android.widget.LinearLayout.LayoutParams)?.weight ?: 0f
                if (weight > 0f) {
                    Box(Modifier.weight(weight)) { ShadowNode(child, depth + 1) }
                } else {
                    ShadowNode(child, depth + 1)
                }
            }
        }
    } else {
        ViewGroupColumnNode(layout, depth)
    }
}

@Composable
private fun ViewGroupColumnNode(group: ViewGroup, depth: Int) {
    val visibleChildren = group.children.filter { it.visibility != View.GONE }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp), modifier = Modifier.fillMaxWidth()) {
        visibleChildren.forEach { ShadowNode(it, depth + 1) }
    }
}

@Composable
private fun ScrollNode(scroll: android.widget.ScrollView) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(max = 520.dp)
            .verticalScroll(rememberScrollState()),
    ) {
        scroll.children.forEach { ShadowNode(it, 2) }
    }
}

@Composable
private fun ListNode(list: android.widget.ListView) {
    val adapter = list.adapter ?: return
    Column(Modifier.fillMaxWidth()) {
        repeat(adapter.getCount()) { position ->
            val row = runCatching { adapter.getView(position, null, list) }.getOrNull()
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .clickable { ShadowUi.dispatch("list-item") { list.performItemClick(position) } }
                    .padding(vertical = 6.dp),
            ) {
                row?.let { ShadowNode(it, 3) }
            }
        }
    }
}

@Composable
private fun RecyclerViewNode(recycler: androidx.recyclerview.widget.RecyclerView) {
    val adapter = recycler.adapter ?: return
    Column(Modifier.fillMaxWidth()) {
        repeat(adapter.getItemCount()) { position ->
            val holder = runCatching {
                adapter.onCreateViewHolder(recycler, adapter.getItemViewType(position))
            }.getOrNull()
            if (holder != null) {
                runCatching {
                    @Suppress("UNCHECKED_CAST")
                    (adapter as androidx.recyclerview.widget.RecyclerView.Adapter<androidx.recyclerview.widget.RecyclerView.ViewHolder>)
                        .onBindViewHolder(holder, position)
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .clickable { ShadowUi.dispatch("rv-item") { holder.itemView.performClick() } },
                ) {
                    ShadowNode(holder.itemView, 3)
                }
            }
        }
    }
}

@Composable
private fun TextNode(view: android.widget.TextView) {
    val text = resolveText(view.text).let { if (view.allCaps) it.uppercase() else it }
    val textColor = if (view.textColor != 0) view.textColor.toComposeColor() else MaterialTheme.colorScheme.onSurface
    if (view.clickListener != null) {
        Surface(
            onClick = { ShadowUi.dispatch("text-click") { view.performClick() } },
            shape = RoundedCornerShape(10.dp),
            color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.35f),
            modifier = Modifier.fillMaxWidth(),
        ) {
            TextViewStyle(text, view, textColor)
        }
    } else {
        TextViewStyle(text, view, textColor)
    }
}

@Composable
private fun TextViewStyle(text: String, view: android.widget.TextView, textColor: Color) {
    Text(
        text = text,
        color = textColor,
        fontSize = (view.textSizePx / 2f).coerceIn(10f, 26f).sp,
        fontWeight = if (view.bold) FontWeight.Bold else FontWeight.Normal,
        fontStyle = if (view.italic) FontStyle.Italic else FontStyle.Normal,
        textAlign = if ((view.gravity and 0x7) == 0x1) TextAlign.Center else null,
        maxLines = if (view.maxLines > 0) view.maxLines else Int.MAX_VALUE,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.padding(
            start = view.paddingLeft.pxToDp(),
            top = view.paddingTop.pxToDp(),
            end = view.paddingRight.pxToDp(),
            bottom = view.paddingBottom.pxToDp(),
        ),
    )
}

@Composable
private fun ButtonNode(view: android.widget.Button) {
    val resolvedText = resolveText(view.text).let { if (view.allCaps) it.uppercase() else it }
    Button(
        onClick = { ShadowUi.dispatch("button-click") { view.performClick() } },
        shape = RoundedCornerShape(10.dp),
        colors = ButtonDefaults.buttonColors(
            containerColor = MaterialTheme.colorScheme.primary,
            contentColor = MaterialTheme.colorScheme.onPrimary,
        ),
        modifier = Modifier
            .fillMaxWidth()
            .padding(
                start = view.paddingLeft.pxToDp(),
                top = view.paddingTop.pxToDp(),
                end = view.paddingRight.pxToDp(),
                bottom = view.paddingBottom.pxToDp(),
            ),
    ) {
        Text(
            text = resolvedText,
            fontSize = (view.textSizePx / 2f).coerceIn(11f, 17f).sp,
            fontWeight = if (view.bold) FontWeight.Bold else FontWeight.Medium,
        )
    }
}

@Composable
private fun EditTextNode(view: android.widget.EditText) {
    val isPassword = (view.inputType and 0x81) == 0x81 || (view.inputType and 128) == 128
    val isNumber = (view.inputType and 2) == 2
    var textValue by remember(view) { mutableStateOf(view.text?.toString().orEmpty()) }

    DisposableEffect(view) {
        val watcher = object : android.text.TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: android.text.Editable?) {
                val updated = s?.toString().orEmpty()
                if (textValue != updated) textValue = updated
            }
        }
        view.addTextChangedListener(watcher)
        onDispose { view.removeTextChangedListener(watcher) }
    }

    val hint = resolveText(view.hint).takeIf { it.isNotBlank() }
    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        OutlinedTextField(
            value = textValue,
            onValueChange = { updated ->
                textValue = updated
                view.setTextFromUi(updated)
            },
            label = hint?.let { { Text(it) } },
            singleLine = view.singleLine,
            visualTransformation = if (isPassword) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = KeyboardOptions(keyboardType = if (isNumber) KeyboardType.Number else KeyboardType.Text),
            shape = RoundedCornerShape(10.dp),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

@Composable
private fun SwitchNode(view: android.widget.Switch) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable { ShadowUi.dispatch("switch-toggle") { view.toggle() } }
            .padding(vertical = 8.dp, horizontal = 4.dp),
    ) {
        Column(Modifier.weight(1f)) {
            val resolved = resolveText(view.text)
            if (resolved.isNotEmpty()) {
                Text(resolved, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
            }
        }
        Spacer(Modifier.width(12.dp))
        Switch(
            checked = view.isChecked,
            onCheckedChange = { checked -> ShadowUi.dispatch("switch-change") { view.isChecked = checked } },
        )
    }
}

@Composable
private fun CheckBoxNode(view: android.widget.CheckBox) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable { ShadowUi.dispatch("checkbox-toggle") { view.toggle() } }
            .padding(vertical = 6.dp),
    ) {
        Checkbox(
            checked = view.isChecked,
            onCheckedChange = { checked -> ShadowUi.dispatch("checkbox-change") { view.isChecked = checked } },
        )
        val resolved = resolveText(view.text)
        if (resolved.isNotEmpty()) {
            Text(resolved, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(start = 8.dp))
        }
    }
}

@Composable
private fun RadioButtonNode(view: android.widget.RadioButton) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable { ShadowUi.dispatch("radio-toggle") { view.isChecked = true } }
            .padding(vertical = 4.dp),
    ) {
        RadioButton(
            selected = view.isChecked,
            onClick = { ShadowUi.dispatch("radio-select") { view.isChecked = true } },
        )
        val resolved = resolveText(view.text)
        if (resolved.isNotEmpty()) {
            Text(resolved, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(start = 8.dp))
        }
    }
}

@Composable
private fun IconButtonNode(view: android.widget.ImageButton) {
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(34.dp)
            .clip(RoundedCornerShape(8.dp))
            .clickable { ShadowUi.dispatch("icon-button") { view.performClick() } },
    ) {
        Text("⚙", fontSize = 16.sp, color = MaterialTheme.colorScheme.onSurface)
    }
}

@Composable
private fun ProgressNode(view: android.widget.ProgressBar) {
    if (view.isIndeterminate) {
        LinearProgressIndicator(modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp))
    } else {
        val fraction = if (view.max > 0) (view.progress.toFloat() / view.max).coerceIn(0f, 1f) else 0f
        LinearProgressIndicator(progress = { fraction }, modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp))
    }
}

@Composable
private fun PlainViewNode(view: View) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .then(
                if (view.clickListener != null) {
                    Modifier.clickable { ShadowUi.dispatch("plain-view-click") { view.performClick() } }
                } else {
                    Modifier
                },
            ),
    )
}

@Composable
private fun SpinnerNode(spinner: android.widget.Spinner) {
    var expanded by remember { mutableStateOf(false) }
    val version by ShadowUi.version.collectAsState()
    val items = remember(spinner.adapter, version) {
        val list = mutableListOf<String>()
        when (val adapter = spinner.adapter) {
            is android.widget.ArrayAdapter<*> -> {
                for (i in 0 until adapter.count) list.add(adapter.getItem(i)?.toString().orEmpty())
            }
            is android.widget.ListAdapter -> {
                for (i in 0 until adapter.getCount()) list.add(adapter.getItem(i)?.toString().orEmpty())
            }
        }
        list
    }
    val prompt = spinner.prompt?.toString()?.takeIf { it.isNotBlank() } ?: "Select an option"
    val selectedIndex = spinner.selectedItemPosition.coerceIn(0, (items.size - 1).coerceAtLeast(0))
    val selectedText = items.getOrNull(selectedIndex) ?: prompt

    Box(modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Surface(
            onClick = { expanded = true },
            shape = RoundedCornerShape(10.dp),
            color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.5f),
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(selectedText, style = MaterialTheme.typography.bodyMedium)
                Text("▾", fontSize = 14.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        DropdownMenu(
            expanded = expanded,
            onDismissRequest = { expanded = false },
            modifier = Modifier.widthIn(min = 240.dp),
        ) {
            if (items.isEmpty()) {
                DropdownMenuItem(text = { Text(prompt) }, onClick = { expanded = false })
            } else {
                items.forEachIndexed { index, item ->
                    DropdownMenuItem(
                        text = {
                            Text(
                                text = item,
                                fontWeight = if (index == selectedIndex) FontWeight.Bold else FontWeight.Normal,
                                color = if (index == selectedIndex) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                            )
                        },
                        onClick = {
                            expanded = false
                            ShadowUi.dispatch("spinner-select") { spinner.setSelection(index) }
                        },
                    )
                }
            }
        }
    }
}
