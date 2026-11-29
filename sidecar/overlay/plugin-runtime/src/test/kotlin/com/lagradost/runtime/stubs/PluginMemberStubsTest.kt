package com.lagradost.runtime.stubs

import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.os.Message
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
    }

    @Test
    fun `members of the pinned stubs are all still there`() {
        assertNotNull(Uri::class.java.getMethod("getHost"))
        assertNotNull(Uri::class.java.getMethod("getQueryParameter", String::class.java))
        assertNotNull(Message::class.java.getMethod("obtain"))
        assertNotNull(Message::class.java.getField("obj"))
        assertNotNull(Canvas::class.java.getConstructor())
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
    fun `a canvas over a bitmap draws nothing and does not fail`() {
        val canvas = Canvas(Bitmap())
        canvas.drawColor(0)
        canvas.save()
        canvas.restore()
    }
}
