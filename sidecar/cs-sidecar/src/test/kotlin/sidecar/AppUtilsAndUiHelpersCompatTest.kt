package sidecar

import android.app.Activity
import android.content.Context
import android.widget.TextView
import com.lagradost.cloudstream3.CommonActivity
import com.lagradost.cloudstream3.FocusDirection
import com.lagradost.cloudstream3.MainActivity
import com.lagradost.cloudstream3.ui.player.SubtitleData
import com.lagradost.cloudstream3.ui.player.SubtitleOrigin
import com.lagradost.cloudstream3.ui.settings.Globals
import com.lagradost.cloudstream3.utils.AppContextUtils
import com.lagradost.cloudstream3.utils.AppContextUtils.getApiDubstatusSettings
import com.lagradost.cloudstream3.utils.AppContextUtils.getApiProviderLangSettings
import com.lagradost.cloudstream3.utils.AppContextUtils.getApiTypeSettings
import com.lagradost.cloudstream3.utils.AppContextUtils.html
import com.lagradost.cloudstream3.utils.AppUtils.parseJson
import com.lagradost.cloudstream3.utils.SnackbarHelper
import com.lagradost.cloudstream3.utils.SyncUtil
import com.lagradost.cloudstream3.utils.UIHelper
import com.lagradost.cloudstream3.utils.UIHelper.checkWrite
import com.lagradost.cloudstream3.utils.UIHelper.getSpanCount
import com.lagradost.cloudstream3.utils.UIHelper.toDp
import com.lagradost.cloudstream3.utils.UIHelper.toPx
import com.lagradost.cloudstream3.utils.UiText
import com.lagradost.cloudstream3.utils.setText
import com.lagradost.cloudstream3.utils.setTextHtml
import com.lagradost.cloudstream3.utils.txt
import java.io.ByteArrayOutputStream
import java.io.PrintStream
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class AppUtilsAndUiHelpersCompatTest {
    @Test
    fun `CommonActivity showToast overloads never write to stdout and expose screen metrics and events`() {
        val originalOut = System.out
        val outBuf = ByteArrayOutputStream()
        System.setOut(PrintStream(outBuf, true, "UTF-8"))
        try {
            val act = Activity()
            CommonActivity.setActivityInstance(act)
            CommonActivity.showToast("hello")
            CommonActivity.showToast(123)
            CommonActivity.showToast(txt("from ui text"))
            CommonActivity.showToast(act, txt("with act"), 0)
            CommonActivity.showToast(act, 456, 0)
            CommonActivity.showToast(act, "direct", 0)
            SnackbarHelper.showSnackbar(act, txt("snack msg"))
            SnackbarHelper.showSnackbar(act, "snack str")
        } finally {
            System.setOut(originalOut)
        }
        assertEquals("", outBuf.toString("UTF-8"), "toasts and snackbars must never pollute protocol stdout")
        assertTrue(CommonActivity.screenWidth >= CommonActivity.screenHeight)
        assertEquals(4, FocusDirection.entries.size)
        assertEquals(0, CommonActivity.`$stable`)
    }

    @Test
    fun `MainActivity, Globals, and TextUtil preserve pinned members and add official helpers`() {
        assertEquals(0, MainActivity.`$stable`)
        assertEquals(0, Globals.`$stable`)
        assertTrue(Globals.isLayout(Globals.TV))
        assertTrue(Globals.isLandscape())

        val tv = TextView(Context())
        tv.setText(txt("Title"))
        assertEquals("Title", tv.text.toString())
        tv.setTextHtml(txt("<b>Bold</b>"))
        assertEquals("<b>Bold</b>", tv.text.toString())

        assertEquals(0, UiText.`$stable`)
        assertEquals(0, UiText.DynamicString.`$stable`)
        assertEquals(0, UiText.StringResource.`$stable`)
    }

    @Test
    fun `AppContextUtils, UIHelper, and SyncUtil work safely on desktop`() {
        assertEquals("Hello world", "<p>Hello <b>world</b></p>".html().toString())

        val subs = setOf(
            SubtitleData("English", "(2)", "u2", SubtitleOrigin.URL, "text/vtt", emptyMap(), "en"),
            SubtitleData("English", "(1)", "u1", SubtitleOrigin.URL, "text/vtt", emptyMap(), "en"),
            SubtitleData("Arabic", "", "u0", SubtitleOrigin.URL, "text/vtt", emptyMap(), "ar"),
        )
        val sorted = AppContextUtils.sortSubs(subs)
        assertEquals(listOf("u0", "u1", "u2"), sorted.map { it.url })

        val ctx = Context()
        assertTrue(ctx.getApiProviderLangSettings().isNotEmpty())
        assertTrue(ctx.getApiDubstatusSettings().isNotEmpty())
        assertTrue(ctx.getApiTypeSettings().isNotEmpty())
        assertFalse(ctx.checkWrite())
        assertEquals(6, ctx.getSpanCount(false))
        assertEquals(3, ctx.getSpanCount(true))
        assertTrue(16.toPx > 0)
        assertTrue(16.toDp >= 0)
        UIHelper.clipboardHelper(txt("copy"), "ignored")

        val page = parseJson<SyncUtil.SyncPage>(
            """{"Pages":{"Gogoanime":{"1":{"url":"https://example.test/gogo"}}}}""",
        )
        assertEquals("https://example.test/gogo", page.pages?.gogoanime?.get("1")?.url)
        for (cls in listOf(SyncUtil::class.java, AppContextUtils::class.java, UIHelper::class.java, SnackbarHelper::class.java)) {
            assertEquals(Int::class.javaPrimitiveType, cls.getDeclaredField("\$stable").type)
        }
    }
}
