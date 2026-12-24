package android.view

import android.content.Context
import android.content.res.DesktopAttributes
import android.content.res.DesktopResourceRegistry
import android.util.AttributeSet
import org.xmlpull.v1.XmlPullParser

/** Overlay of the pinned stub: builds the views an XML layout names, as AOSP's inflater does. */
open class LayoutInflater protected constructor(val context: Context?) {
    /** Makes views before the inflater itself does. */
    interface Factory {
        fun onCreateView(name: String, context: Context, attrs: AttributeSet): View?
    }

    interface Factory2 : Factory {
        fun onCreateView(parent: View?, name: String, context: Context, attrs: AttributeSet): View?
    }

    var factory: Factory? = null
    var factory2: Factory2? = null

    open fun cloneInContext(newContext: Context?): LayoutInflater = LayoutInflater(newContext)

    open fun inflate(resource: Int, root: ViewGroup?): View? = inflate(resource, root, root != null)

    open fun inflate(resource: Int, root: ViewGroup?, attachToRoot: Boolean): View? {
        FrameworkLayouts.create(resource, context)?.let { return join(it, null, root, attachToRoot) }
        val parser = resources()?.getLayout(resource)
            ?: DesktopResourceRegistry.getLayoutParser(resource)
            ?: return root
        return inflate(parser, root, attachToRoot)
    }

    private fun resources() = context?.resources

    open fun inflate(parser: XmlPullParser?, root: ViewGroup?): View? = inflate(parser, root, root != null)

    open fun inflate(parser: XmlPullParser?, root: ViewGroup?, attachToRoot: Boolean): View? {
        if (parser == null) return root
        while (parser.eventType != XmlPullParser.START_TAG) {
            if (parser.eventType == XmlPullParser.END_DOCUMENT) throw InflateException("No start tag found!")
            parser.next()
        }
        val attributes = attributesOf(parser)
        if (parser.name == "merge") {
            if (root == null || !attachToRoot) {
                throw InflateException("<merge /> can be used only with a valid ViewGroup root and attachToRoot=true")
            }
            children(parser, root)
            return root
        }
        val view = create(null, parser.name.orEmpty(), attributes)
        val params = root?.generateLayoutParams(attributes)
        if (view is ViewGroup) children(parser, view) else skip(parser)
        view.finishInflate()
        return join(view, params, root, attachToRoot)
    }

    private fun join(view: View, params: ViewGroup.LayoutParams?, root: ViewGroup?, attach: Boolean): View {
        if (root == null) return view
        if (attach) {
            if (params != null) root.addView(view, params) else root.addView(view)
            return root
        }
        if (params != null) view.layoutParams = params
        return view
    }

    /** The current element's attributes, which stay as they are when the parser moves on. */
    private fun attributesOf(parser: XmlPullParser): AttributeSet =
        parser as? AttributeSet ?: throw InflateException("${parser.positionDescription()}: not a compiled layout")

    private fun XmlPullParser.positionDescription(): String = "<$name>"

    private fun children(parser: XmlPullParser, parent: ViewGroup) {
        var event = parser.next()
        while (event != XmlPullParser.END_TAG && event != XmlPullParser.END_DOCUMENT) {
            if (event == XmlPullParser.START_TAG) child(parser, parent)
            event = parser.next()
        }
    }

    private fun child(parser: XmlPullParser, parent: ViewGroup) {
        val attributes = attributesOf(parser)
        when (val name = parser.name.orEmpty()) {
            "requestFocus" -> {
                parent.post { parent.requestFocus() }
                skip(parser)
            }
            "tag" -> skip(parser)
            "include" -> {
                include(parent, attributes)
                skip(parser)
            }
            "merge" -> throw InflateException("<merge /> must be the root element")
            else -> {
                val view = create(parent, name, attributes)
                val params = parent.generateLayoutParams(attributes)
                if (view is ViewGroup) children(parser, view) else skip(parser)
                view.finishInflate()
                parent.addView(view, params)
            }
        }
    }

    /** Goes to the end of the element the parser is at. */
    private fun skip(parser: XmlPullParser) {
        var depth = 1
        while (depth > 0) {
            when (parser.next()) {
                XmlPullParser.START_TAG -> depth++
                XmlPullParser.END_TAG -> depth--
                XmlPullParser.END_DOCUMENT -> return
            }
        }
    }

    private fun include(parent: ViewGroup, attributes: AttributeSet) {
        val own = DesktopAttributes.of(attributes, context) ?: return
        val layout = own.resourceId("layout")
        if (layout == 0) throw InflateException("You must specify a layout in the include tag")
        val before = parent.childCount
        inflate(layout, parent, true)
        val added = if (parent.childCount == before + 1) parent.getChildAt(before) else null
        if (added != null) {
            own.resourceId("id").takeIf { it != 0 }?.let { added.id = it }
            if (own.has("layout_width") && own.has("layout_height")) {
                added.layoutParams = parent.generateLayoutParams(attributes)
            }
        }
    }

    private fun create(parent: View?, name: String, attributes: AttributeSet): View {
        val named = if (name == "view") attributes.getAttributeValue(null, "class").orEmpty() else name
        val from = context ?: android.content.DesktopContextProvider.context
        factory2?.onCreateView(parent, named, from, attributes)?.let { return it }
        factory?.onCreateView(named, from, attributes)?.let { return it }
        return LayoutViews.create(named, from, attributes)
            ?: throw InflateException("Error inflating class $named")
    }

    companion object {
        @JvmStatic
        fun from(context: Context?): LayoutInflater = LayoutInflater(context)
    }
}
