package sidecar.settingsui

import android.webkit.DesktopCookies
import com.fasterxml.jackson.annotation.JsonIgnoreProperties
import okhttp3.Cookie
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** One cookie as the page browser knows it (`core_model::PageCookie`). */
@JsonIgnoreProperties(ignoreUnknown = true)
internal data class PageCookie(
    val name: String,
    val value: String,
    /** With a leading dot when the site's subdomains get it too. */
    val domain: String,
    val path: String,
    val secure: Boolean = false,
    val httpOnly: Boolean = false,
    /** Seconds since 1970; `null` for one that ends with the browser. */
    val expires: Double? = null,
) {
    fun isSameAs(other: PageCookie) = name == other.name && domain == other.domain && path == other.path

    fun hasEnded(now: Double) = expires != null && expires <= now

    fun goesTo(url: HttpUrl): Boolean {
        val site = domain.removePrefix(".")
        val isForHost = url.host == site || domain.startsWith(".") && url.host.endsWith(".$site")
        return isForHost && isForPath(url.encodedPath) && (!secure || url.isHttps)
    }

    private fun isForPath(asked: String) =
        asked == path || asked.startsWith(path) && (path.endsWith("/") || asked[path.length] == '/')
}

/** A change the plugin made, for the page browser. */
internal sealed interface CookieChange {
    /** Goes up with every change, see [PluginCookies.replace]. */
    val revision: Long

    data class Set(override val revision: Long, val cookie: PageCookie) : CookieChange
    data class Clear(override val revision: Long) : CookieChange
}

/**
 * The cookies of the plugin's web pages, behind Android's `CookieManager`. The browser has the real
 * ones; it tells all of them whenever one changed, because plugins ask for them at any moment, on
 * any thread, and want the answer at once.
 */
internal class PluginCookies(private val now: () -> Double = { System.currentTimeMillis() / MILLIS }) : DesktopCookies {
    private val lock = Any()
    private var cookies = listOf<PageCookie>()
    private var revision = 0L
    private var listener: ((CookieChange) -> Unit)? = null

    override fun set(url: String, value: String): Boolean {
        val site = addressOf(url) ?: return false
        val cookie = parsed(site, value) ?: return false
        synchronized(lock) {
            cookies = cookies.filterNot(cookie::isSameAs) + listOfNotNull(cookie.takeUnless { it.hasEnded(now()) })
            tell { CookieChange.Set(it, cookie) }
        }
        return true
    }

    override fun get(url: String): String? {
        val site = addressOf(url) ?: return null
        val all = synchronized(lock) { cookies }
        return all.filter { it.goesTo(site) && !it.hasEnded(now()) }
            .sortedByDescending { it.path.length }
            .joinToString("; ") { "${it.name}=${it.value}" }
            .ifEmpty { null }
    }

    override fun remove(sessionOnly: Boolean): Boolean = synchronized(lock) {
        val (removed, kept) = cookies.partition { !sessionOnly || it.expires == null }
        cookies = kept
        // The browser may have cookies that nobody has looked at yet.
        if (!sessionOnly) tell(CookieChange::Clear)
        else removed.forEach { cookie -> tell { CookieChange.Set(it, cookie.copy(expires = 0.0)) } }
        removed.isNotEmpty()
    }

    override fun any(): Boolean = synchronized(lock) { cookies.isNotEmpty() }

    /**
     * What the browser has now, after the plugin's change [seen]. When the plugin changed something
     * since, this answer is out of date; the next one is on its way.
     */
    fun replace(seen: Long, all: List<PageCookie>) = synchronized(lock) {
        if (seen >= revision) cookies = all
    }

    /**
     * From now on [listener] hears of every change, in order and one at a time; `null` ends that. A
     * browser that starts then knows none of the changes before, so they are counted from zero.
     */
    fun tellTo(listener: ((CookieChange) -> Unit)?) = synchronized(lock) {
        revision = 0L
        this.listener = listener
    }

    private fun tell(change: (Long) -> CookieChange) {
        val listener = listener ?: return
        revision++
        listener(change(revision))
    }

    /** Android adds `http` to an address without one. */
    private fun addressOf(url: String): HttpUrl? =
        (if ("://" in url) url else "http://$url").toHttpUrlOrNull()

    private fun parsed(site: HttpUrl, value: String): PageCookie? {
        val cookie = Cookie.parse(site, value) ?: return null
        return PageCookie(
            name = cookie.name,
            value = cookie.value,
            domain = if (cookie.hostOnly) cookie.domain else ".${cookie.domain}",
            path = cookie.path,
            secure = cookie.secure,
            httpOnly = cookie.httpOnly,
            expires = if (cookie.persistent) (cookie.expiresAt / MILLIS).coerceAtLeast(0.0) else null,
        )
    }

    companion object {
        private const val MILLIS = 1000.0

        /** This program runs one plugin, whose cookies these are. */
        val shared = PluginCookies()
    }
}
