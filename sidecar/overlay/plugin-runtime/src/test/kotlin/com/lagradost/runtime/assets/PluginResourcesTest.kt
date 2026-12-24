package com.lagradost.runtime.assets

import android.content.Context
import android.content.res.AssetManager
import android.content.res.DesktopResourceTable
import android.content.res.Resources
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import com.lagradost.runtime.testsupport.CompiledXml
import com.lagradost.runtime.testsupport.ResourceTable
import com.lagradost.runtime.testsupport.Value
import com.lagradost.runtime.testsupport.Variant
import com.lagradost.runtime.testsupport.element
import org.junit.jupiter.api.Test
import java.util.Random
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertNull

/** Reading a plugin's own texts, colours and layouts. The files are made up here. */
class PluginResourcesTest {
    private val matchParent = Value.number(-1)
    private val wrapContent = Value.number(-2)

    private val table = ResourceTable()
        .add("string", "title", Value.text("Example Settings"))
        .add("string", "title", Value.text("Réglages"), Variant(language = "fr"))
        .add("string", "hint", Value.text("Default"))
        .add("string", "hint", Value.text("English"), Variant(language = "en"))
        .add("string", "alias", Value.reference(0x7F010000))
        .add("color", "card", Value.color(0xFFFFFFFF))
        .add("color", "card", Value.color(0xFF101018), Variant(night = 0x20))
        .add("color", "future", Value.color(0xFF000001))
        .add("color", "future", Value.color(0xFF000002), Variant(sdk = 99))
        .add("dimen", "gap", Value.dp(16))
        .add("layout", "settings", Value.text("res/layout/settings.xml"))

    private fun layout() = CompiledXml.bytes(
        element(
            "LinearLayout",
            "layout_width" to matchParent, "layout_height" to wrapContent,
            "orientation" to Value.number(1), "padding" to Value.reference(table.id("dimen", "gap")),
            children = listOf(
                element(
                    "TextView",
                    "layout_width" to wrapContent, "layout_height" to wrapContent,
                    "text" to Value.reference(table.id("string", "title")),
                    "textColor" to Value.reference(table.id("color", "card")),
                ),
                element("View", "layout_width" to Value.dp(40), "layout_height" to Value.dp(10), "tag" to Value.text("line")),
            ),
        ),
    )

    private fun files(name: String): ByteArray? = when (name) {
        "resources.arsc" -> table.bytes()
        "res/layout/settings.xml" -> layout()
        else -> null
    }

    private val resources = Resources(AssetManager(), DesktopResourceTable.read(::files))

    @Test
    fun `texts, colours and sizes are found by name, as plugins look for them`() {
        val title = resources.getIdentifier("title", "string", "com.example.plugin")
        assertEquals(table.id("string", "title"), title)
        assertEquals("Example Settings", resources.getString(title))
        assertEquals("Example Settings", resources.getString(table.id("string", "alias")))
        assertEquals(16f * resources.displayMetrics.density, resources.getDimension(table.id("dimen", "gap")))
        assertEquals(0, resources.getIdentifier("nothing", "string", "com.example.plugin"))
        assertFailsWith<Resources.NotFoundException> { resources.getString(0x7F010077) }
    }

    @Test
    fun `of several variants the one for an English phone in dark mode is taken`() {
        assertEquals("English", resources.getString(table.id("string", "hint")))
        assertEquals(0xFF101018.toInt(), resources.getColor(table.id("color", "card")))
        assertEquals(0xFF000001.toInt(), resources.getColor(table.id("color", "future")))
    }

    @Test
    fun `a layout becomes the views it names with their attributes`() {
        val context = object : Context() {
            override fun getResources(): Resources = this@PluginResourcesTest.resources
        }
        val root = LayoutInflater.from(context).inflate(table.id("layout", "settings"), null, false)
        val column = assertIs<LinearLayout>(root)
        assertEquals(LinearLayout.VERTICAL, column.orientation)
        val gap = resources.getDimensionPixelSize(table.id("dimen", "gap"))
        assertEquals(gap, column.paddingLeft)
        assertEquals(2, column.childCount)
        val title = assertIs<TextView>(column.getChildAt(0))
        assertEquals("Example Settings", title.text.toString())
        assertEquals(0xFF101018.toInt(), title.currentTextColor)
        val line = assertNotNull(column.findViewWithTag<View>("line"))
        assertEquals(ViewGroup.LayoutParams.WRAP_CONTENT, title.layoutParams.width)
        assertEquals((40 * resources.displayMetrics.density).toInt(), line.layoutParams.width)
    }

    /** The files come from an untrusted plugin: whatever they hold, reading ends and says so. */
    @Test
    fun `damaged tables and layouts are refused or read, but never break the reader`() {
        val whole = table.bytes()
        for (length in 0 until whole.size step 7) {
            DesktopResourceTable.read { if (it == "resources.arsc") whole.copyOf(length) else null }
        }
        val random = Random(7)
        repeat(2_000) {
            val damaged = whole.copyOf()
            repeat(3) { damaged[random.nextInt(damaged.size)] = random.nextInt().toByte() }
            val read = DesktopResourceTable.read { if (it == "resources.arsc") damaged else null } ?: return@repeat
            read.value(table.id("string", "alias"))
            read.style(table.id("string", "title"))
        }
        val file = layout()
        repeat(2_000) {
            val damaged = file.copyOf()
            repeat(3) { damaged[random.nextInt(damaged.size)] = random.nextInt().toByte() }
            val source = Resources(AssetManager(), DesktopResourceTable.read { if (it == "resources.arsc") whole else damaged })
            try {
                source.getLayout(table.id("layout", "settings")).next()
            } catch (_: Resources.NotFoundException) {
                // That is how Android says it.
            }
        }
        assertNull(DesktopResourceTable.read { null })
    }
}
