package android.webkit

import android.os.DesktopMainThread

/** The cookies of the plugin's web pages. Where they are kept is the sidecar's business. */
interface DesktopCookies {
    /** Whether [value], a `Set-Cookie` header, was one that [url] may set. */
    fun set(url: String, value: String): Boolean

    /** What a request to [url] would carry; `null` when that is nothing. */
    fun get(url: String): String?

    /** Whether there was something to remove. */
    fun remove(sessionOnly: Boolean): Boolean

    fun any(): Boolean
}

@android.annotation.Implemented
class CookieManager private constructor() {
    companion object {
        private val INSTANCE = CookieManager()

        /** Set once by the sidecar, before any plugin runs. Desktop only. */
        @JvmField
        @Volatile
        var desktopCookies: DesktopCookies? = null

        @JvmStatic
        fun getInstance(): CookieManager = INSTANCE

        @JvmStatic
        fun allowFileSchemeCookies(): Boolean = false

        @JvmStatic
        fun setAcceptFileSchemeCookies(accept: Boolean) {}
    }

    @Volatile
    private var accepts = true

    fun setAcceptCookie(accept: Boolean) {
        accepts = accept
    }

    fun acceptCookie(): Boolean = accepts

    fun setAcceptThirdPartyCookies(webView: WebView, accept: Boolean) {}

    fun acceptThirdPartyCookies(webView: WebView): Boolean = true

    fun setCookie(url: String, value: String) {
        desktopCookies?.set(url, value)
    }

    fun setCookie(url: String, value: String, callback: ValueCallback<Boolean>?) {
        answer(callback, desktopCookies?.set(url, value) == true)
    }

    fun getCookie(url: String): String? = desktopCookies?.get(url)

    fun removeAllCookies(callback: ValueCallback<Boolean>?) = answer(callback, remove(sessionOnly = false))

    fun removeSessionCookies(callback: ValueCallback<Boolean>?) = answer(callback, remove(sessionOnly = true))

    fun removeAllCookie() {
        remove(sessionOnly = false)
    }

    fun removeSessionCookie() {
        remove(sessionOnly = true)
    }

    /** They are never handed out, so there is nothing to do. */
    fun removeExpiredCookie() {}

    fun hasCookies(): Boolean = desktopCookies?.any() == true

    fun flush() {}

    private fun remove(sessionOnly: Boolean): Boolean = desktopCookies?.remove(sessionOnly) == true

    /** Android answers later and on the main thread, never within the call. */
    private fun answer(callback: ValueCallback<Boolean>?, value: Boolean) {
        if (callback != null) DesktopMainThread.post { callback.onReceiveValue(value) }
    }
}
