package com.lagradost.cloudstream3.syncproviders.providers

/**
 * Stand-in for CloudStream's OpenSubtitles account (app/.../syncproviders/providers/OpenSubtitlesApi.kt).
 *
 * The desktop app has no subtitle accounts (like the other sync stubs here), so only what plugins
 * read is kept: the companion's constants and request headers, with the official app's values.
 * ArabicSiteC sends `OpenSubtitlesApi.headers` with its own subtitle requests; without the class it failed
 * with `NoClassDefFoundError` in search and links.
 */
class OpenSubtitlesApi {
    companion object {
        const val API_KEY = "uyBLgFD17MgrYmA0gSXoKllMJBelOYj2"
        const val HOST = "https://api.opensubtitles.com/api/v1"
        const val TAG = "OPENSUBS"
        const val COOLDOWN_DURATION: Long = 1000L * 30L // cool down after HTTP 429, in ms
        var currentCoolDown: Long = 0L
        const val userAgent = "Cloudstream3 v0.2"
        val headers = mapOf("user-agent" to userAgent, "Api-Key" to API_KEY)
    }
}
