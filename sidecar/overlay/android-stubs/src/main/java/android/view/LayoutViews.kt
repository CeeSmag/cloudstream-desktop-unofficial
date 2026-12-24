package android.view

import android.content.Context
import android.util.AttributeSet

private typealias Maker = (Context, AttributeSet) -> View

/**
 * What an element of a layout becomes in the official app, whose theme swaps Android's widgets for
 * Material's (`MaterialComponentsViewInflater`). Another class of the plugin's own cannot be made
 * here: plugins are kept from reflection, and none of them needs it.
 */
internal object LayoutViews {
    private val makers: Map<String, Maker> = buildMap {
        fun names(names: String, maker: Maker) = names.split(' ').forEach { put(it, maker) }
        names("View") { c, a -> View(c, a) }
        names("TextView AppCompatTextView MaterialTextView") { c, a -> android.widget.TextView(c, a) }
        names("Button AppCompatButton MaterialButton") { c, a -> com.google.android.material.button.MaterialButton(c, a) }
        names("ImageView AppCompatImageView ShapeableImageView") { c, a -> android.widget.ImageView(c, a) }
        names("ImageButton AppCompatImageButton") { c, a -> android.widget.ImageButton(c, a) }
        names("EditText AppCompatEditText AutoCompleteTextView AppCompatAutoCompleteTextView") { c, a ->
            android.widget.EditText(c, a)
        }
        names("TextInputEditText") { c, a -> com.google.android.material.textfield.TextInputEditText(c, a) }
        names("TextInputLayout") { c, a -> com.google.android.material.textfield.TextInputLayout(c, a) }
        names("CheckBox AppCompatCheckBox MaterialCheckBox") { c, a -> android.widget.CheckBox(c, a) }
        names("RadioButton AppCompatRadioButton MaterialRadioButton") { c, a -> android.widget.RadioButton(c, a) }
        names("RadioGroup") { c, a -> android.widget.RadioGroup(c, a) }
        names("ToggleButton") { c, a -> android.widget.ToggleButton(c, a) }
        names("Switch SwitchCompat SwitchMaterial") { c, a -> androidx.appcompat.widget.SwitchCompat(c, a) }
        names("MaterialSwitch") { c, a -> com.google.android.material.materialswitch.MaterialSwitch(c, a) }
        names("ProgressBar ContentLoadingProgressBar") { c, a -> android.widget.ProgressBar(c, a) }
        names("SeekBar AppCompatSeekBar") { c, a -> android.widget.SeekBar(c, a) }
        names("Spinner AppCompatSpinner") { c, a -> android.widget.Spinner(c, a) }
        names("ListView") { c, a -> android.widget.ListView(c, a) }
        names("Space") { c, a -> android.widget.Space(c, a) }
        names("LinearLayout LinearLayoutCompat") { c, a -> android.widget.LinearLayout(c, a) }
        names("FrameLayout CoordinatorLayout") { c, a -> android.widget.FrameLayout(c, a) }
        names("RelativeLayout") { c, a -> android.widget.RelativeLayout(c, a) }
        names("ScrollView") { c, a -> android.widget.ScrollView(c, a) }
        names("HorizontalScrollView") { c, a -> android.widget.HorizontalScrollView(c, a) }
        names("NestedScrollView") { c, a -> androidx.core.widget.NestedScrollView(c, a) }
        names("RecyclerView") { c, a -> androidx.recyclerview.widget.RecyclerView(c, a) }
        names("CardView") { c, a -> androidx.cardview.widget.CardView(c, a) }
        names("MaterialCardView") { c, a -> com.google.android.material.card.MaterialCardView(c, a) }
        names("WebView") { c, a -> android.webkit.WebView(c, a) }
    }

    fun create(name: String, context: Context, attributes: AttributeSet): View? =
        makers[name.substringAfterLast('.')]?.invoke(context, attributes)
}
