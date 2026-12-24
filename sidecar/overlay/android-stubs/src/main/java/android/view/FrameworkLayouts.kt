package android.view

import android.content.Context
import android.graphics.drawable.WidgetDrawable
import android.text.TextUtils
import android.widget.CheckedTextView
import android.widget.LinearLayout
import android.widget.TextView

/** Android's own row layouts (`android.R.layout.simple_...`), which plugins give to their adapters. */
internal object FrameworkLayouts {
    fun create(id: Int, context: Context?): View? {
        val density = (context?.resources ?: android.content.res.Resources()).displayMetrics.density
        fun px(dp: Float) = (dp * density + 0.5f).toInt()
        fun row(view: TextView, side: Float): TextView = view.apply {
            this.id = android.R.id.text1
            textSize = 16f
            gravity = Gravity.CENTER_VERTICAL
            setMinHeight(px(48f))
            setPadding(px(side), 0, px(side), 0)
            layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        }
        fun marked(kind: WidgetDrawable.Kind): View {
            val view = CheckedTextView(context)
            row(view, 16f)
            view.checkMarkDrawable = WidgetDrawable(kind, density)
            return view
        }
        return when (id) {
            android.R.layout.simple_list_item_1 -> row(TextView(context), 16f)
            android.R.layout.simple_spinner_item -> row(TextView(context), 8f).apply {
                setMinHeight(0)
                setSingleLine(true)
                ellipsize = TextUtils.TruncateAt.MARQUEE
            }
            android.R.layout.simple_spinner_dropdown_item -> row(CheckedTextView(context), 16f).apply {
                setSingleLine(true)
                ellipsize = TextUtils.TruncateAt.MARQUEE
            }
            android.R.layout.simple_list_item_2 -> twoLines(context, ::px)
            android.R.layout.simple_list_item_checked -> marked(WidgetDrawable.Kind.CHECK_MARK)
            android.R.layout.simple_list_item_single_choice -> marked(WidgetDrawable.Kind.RADIO)
            android.R.layout.simple_list_item_multiple_choice -> marked(WidgetDrawable.Kind.CHECK_BOX)
            else -> null
        }
    }

    private fun twoLines(context: Context?, px: (Float) -> Int): View = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(px(16f), px(8f), px(16f), px(8f))
        minimumHeight = px(64f)
        addView(TextView(context).apply { id = android.R.id.text1; textSize = 16f })
        addView(TextView(context).apply { id = android.R.id.text2; textSize = 14f })
    }
}
