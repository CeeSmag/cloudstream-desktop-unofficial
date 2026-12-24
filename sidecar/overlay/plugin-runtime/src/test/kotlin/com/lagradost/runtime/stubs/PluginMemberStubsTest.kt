package com.lagradost.runtime.stubs

import android.app.Dialog
import android.app.UiModeManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.LayerDrawable
import android.net.Uri
import android.os.Message
import android.os.SystemClock
import android.webkit.DownloadListener
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * Contract tests for the members example-owner-a plugins link to that the pinned stubs lacked
 * (api-scanner `MISSING_MEMBER`, which is a `NoSuchMethodError` when the code runs): exact JVM
 * signatures first, then what each one does on the desktop.
 */
class PluginMemberStubsTest {
    private fun returnType(owner: Class<*>, name: String, vararg params: Class<*>): Class<*> =
        owner.getMethod(name, *params).returnType

    @Test
    fun `every missing member now has the exact Android signature`() {
        val bool = Boolean::class.javaPrimitiveType!!
        assertEquals(String::class.java, returnType(Uri::class.java, "getAuthority"))
        assertEquals(Void.TYPE, returnType(Message::class.java, "sendToTarget"))
        assertEquals(bool, returnType(PackageManager::class.java, "hasSystemFeature", String::class.java))
        assertEquals(Void.TYPE, returnType(WebSettings::class.java, "setGeolocationEnabled", bool))
        assertEquals(Void.TYPE, returnType(WebView::class.java, "setDownloadListener", DownloadListener::class.java))
        assertEquals(
            Void.TYPE,
            returnType(WebViewClient::class.java, "doUpdateVisitedHistory", WebView::class.java, String::class.java, bool),
        )
        assertNotNull(Canvas::class.java.getConstructor(Bitmap::class.java))
        assertEquals(Int::class.javaPrimitiveType!!, returnType(Canvas::class.java, "save"))
        assertEquals(Void.TYPE, returnType(Canvas::class.java, "drawPath", Path::class.java, Paint::class.java))
        assertNotNull(Dialog::class.java.getConstructor(Context::class.java, Int::class.javaPrimitiveType!!))
        assertEquals(Int::class.javaPrimitiveType!!, returnType(UiModeManager::class.java, "getCurrentModeType"))
        assertEquals(Long::class.javaPrimitiveType!!, returnType(SystemClock::class.java, "uptimeMillis"))
    }

    @Test
    fun `members of the pinned stubs are all still there`() {
        assertNotNull(Uri::class.java.getMethod("getHost"))
        assertNotNull(Uri::class.java.getMethod("getQueryParameter", String::class.java))
        assertNotNull(Message::class.java.getMethod("obtain"))
        assertNotNull(Message::class.java.getField("obj"))
        assertNotNull(Canvas::class.java.getConstructor())
        assertNotNull(Dialog::class.java.getConstructor(Context::class.java))
        assertNotNull(Dialog::class.java.getMethod("show"))
        assertNotNull(Dialog::class.java.getMethod("dismiss"))
        assertNotNull(Dialog::class.java.getMethod("getWindow"))
        assertNotNull(WebViewClient::class.java.getMethod("onPageFinished", WebView::class.java, String::class.java))
        assertNotNull(PackageManager::class.java.getMethod("getPackageInfo", String::class.java, Int::class.javaPrimitiveType))
    }

    @Test
    fun `getAuthority gives user info host and port like Android`() {
        assertEquals("user@example.com:8443", Uri.parse("https://user@example.com:8443/a?b=c").authority)
        assertEquals("example.com", Uri.parse("https://example.com/path").authority)
        assertNull(Uri.parse("mailto:someone@example.com").authority, "an opaque address has no authority")
        assertNull(Uri.parse("not a uri").authority, "an address java.net.URI cannot read has none")
    }

    @Test
    fun `sendToTarget without a target does nothing`() {
        val message = Message.obtain().apply { what = 7 }
        message.sendToTarget()
        assertEquals(7, message.what)
    }

    @Test
    fun `the desktop has no Android system features`() {
        val manager = PackageManager()
        assertFalse(manager.hasSystemFeature("android.software.leanback"))
        assertFalse(manager.hasSystemFeature("android.hardware.touchscreen"))
    }

    @Test
    fun `geolocation flag is kept on the settings`() {
        val settings = WebView(Context()).settings
        settings.setGeolocationEnabled(false)
        assertFalse(settings.geolocationEnabled)
        settings.setGeolocationEnabled(true)
        assertTrue(settings.geolocationEnabled)
    }

    @Test
    fun `a download listener can be set and is never called`() {
        var calls = 0
        val webView = WebView(Context())
        webView.setDownloadListener { _, _, _, _, _ -> calls++ }
        webView.loadUrl("https://example.com/file.mp4")
        assertEquals(0, calls)
    }

    @Test
    fun `a client overriding doUpdateVisitedHistory can call super`() {
        val visited = mutableListOf<String>()
        val client = object : WebViewClient() {
            override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
                super.doUpdateVisitedHistory(view, url, isReload)
                visited += url
            }
        }
        client.doUpdateVisitedHistory(WebView(Context()), "https://example.com/", false)
        assertEquals(listOf("https://example.com/"), visited)
    }

    @Test
    fun `a canvas over a bitmap tracks save depth and draws paths safely`() {
        val canvas = Canvas(Bitmap())
        val path = Path().apply {
            moveTo(0f, 0f)
            lineTo(10f, 10f)
            close()
        }
        assertFalse(path.isEmpty)
        canvas.drawColor(0)
        assertEquals(1, canvas.save())
        assertEquals(2, canvas.save())
        canvas.drawPath(path, Paint())
        canvas.restore()
        assertEquals(2, canvas.saveCount)
        // A canvas starts with one state, which cannot be taken away.
        canvas.restoreToCount(0)
        assertEquals(1, canvas.saveCount)
    }

    @Test
    fun `themed Dialog, UiModeManager, LayerDrawable, and SystemClock behave safely`() {
        val context = Context()
        val dialog = Dialog(context, 0x0103000a)
        assertEquals(context, dialog.context)
        val uiMode = context.getSystemService(Context.UI_MODE_SERVICE) as UiModeManager
        assertEquals(UiModeManager.UI_MODE_TYPE_NORMAL, uiMode.currentModeType)
        val layer = LayerDrawable(arrayOf(ColorDrawable(0), ColorDrawable(1)))
        assertEquals(2, layer.numberOfLayers)
        assertNotNull(layer.getDrawable(1))
        assertNull(layer.getDrawable(2))
        assertTrue(SystemClock.uptimeMillis() >= 0L)
        assertTrue(SystemClock.elapsedRealtime() >= 0L)
    }
}
