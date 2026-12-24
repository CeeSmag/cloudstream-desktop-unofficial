/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/utils/AppContextUtils.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Preserves non-UI helper methods plugins link against: subtitle sorting, API/language/dub/type
 *   preference queries, quality filters, trailer toggle, RTL checks, and HTML-to-text conversion.
 * - Stripped Android TV WatchNext ContentResolver queries, Cast, RecyclerView/ViewPager2 private
 *   field reflection, and browser launch intents.
 */
package com.lagradost.cloudstream3.utils

import android.content.Context
import android.content.DialogInterface
import android.text.SpannableStringBuilder
import android.util.Log
import android.view.View
import androidx.appcompat.app.AlertDialog
import androidx.core.text.HtmlCompat
import androidx.preference.PreferenceManager
import com.lagradost.cloudstream3.APIHolder.apis
import com.lagradost.cloudstream3.AllLanguagesName
import com.lagradost.cloudstream3.DubStatus
import com.lagradost.cloudstream3.HomePageList
import com.lagradost.cloudstream3.LoadResponse
import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.SearchResponse
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.ui.player.SubtitleData

object AppContextUtils {

    fun View.isLtr(): Boolean = true

    fun View.isRtl(): Boolean = false

    fun String?.html(): CharSequence {
        val text = this ?: return SpannableStringBuilder("")
        return runCatching { HtmlCompat.fromHtml(text, HtmlCompat.FROM_HTML_MODE_LEGACY) }.getOrDefault(text)
    }

    /** Only for a television on the official app, which has no pointer; here there is always a mouse. */
    @Suppress("UnusedReceiverParameter", "UNUSED_PARAMETER")
    fun AlertDialog.setDefaultFocus(buttonFocus: Int = DialogInterface.BUTTON_NEGATIVE) = Unit

    /** Opens a title's page in the official app. A plugin here runs apart from the app's pages. */
    @Suppress("UNUSED_PARAMETER")
    fun loadResult(url: String, apiName: String, name: String, startAction: Int = 0, startValue: Int = 0) {
        Log.i("AppContextUtils", "A plugin asked to open a title; plugins cannot do that here")
    }

    /** Sort subtitles by originalName then nameSuffix (matches official CloudStream). */
    fun sortSubs(subs: Set<SubtitleData>): List<SubtitleData> {
        return subs.sortedWith(
            compareBy<SubtitleData> { it.originalName }
                .thenBy { it.nameSuffix },
        )
    }

    fun Context.getApiSettings(): HashSet<String> {
        val hashSet = HashSet<String>()
        val activeLangs = getApiProviderLangSettings()
        val hasUniversal = activeLangs.contains(AllLanguagesName)
        hashSet.addAll(
            apis.filter { hasUniversal || activeLangs.contains(it.lang) }
                .map { it.name },
        )
        return hashSet
    }

    fun Context.getApiDubstatusSettings(): HashSet<DubStatus> {
        val settingsManager = PreferenceManager.getDefaultSharedPreferences(this)
        val defaults = DubStatus.entries.toHashSet()
        val list = settingsManager.getStringSet(
            "display_sub_key",
            defaults.map { it.name }.toMutableSet(),
        ) ?: return defaults
        val names = defaults.map { it.name }.toHashSet()
        return list.filter { names.contains(it) }.map { DubStatus.valueOf(it) }.toHashSet()
    }

    fun Context.getApiProviderLangSettings(): HashSet<String> {
        val settingsManager = PreferenceManager.getDefaultSharedPreferences(this)
        val defaults = hashSetOf(AllLanguagesName)
        val list = settingsManager.getStringSet("provider_lang_key", defaults)
        return if (list.isNullOrEmpty()) defaults else list.toHashSet()
    }

    fun Context.getApiTypeSettings(): HashSet<TvType> {
        val settingsManager = PreferenceManager.getDefaultSharedPreferences(this)
        val defaults = TvType.entries.toHashSet()
        val list = settingsManager.getStringSet(
            "search_types_list_key",
            defaults.map { it.name }.toMutableSet(),
        )
        if (list.isNullOrEmpty()) return defaults
        val names = defaults.map { it.name }.toHashSet()
        val realSet = list.filter { names.contains(it) }.map { TvType.valueOf(it) }.toHashSet()
        return realSet.ifEmpty { defaults }
    }

    fun Context.updateHasTrailers() {
        val prefs = PreferenceManager.getDefaultSharedPreferences(this)
        LoadResponse.isTrailersEnabled = prefs.getBoolean("show_trailers_key", true)
    }

    fun Context.shouldShowPlayerMetadata(): Boolean {
        val prefs = PreferenceManager.getDefaultSharedPreferences(this)
        return prefs.getBoolean("show_player_metadata_key", true)
    }

    fun Context.filterProviderByPreferredMedia(hasHomePageIsRequired: Boolean = true): List<MainAPI> {
        val defaults = TvType.entries
            .sorted()
            .filter { it != TvType.NSFW }
            .map { it.ordinal }
        val defaultSet = defaults.map { it.toString() }.toSet()
        val currentPrefMedia = runCatching {
            PreferenceManager.getDefaultSharedPreferences(this)
                .getStringSet("prefer_media_type_key", defaultSet)
                ?.mapNotNull { it.toIntOrNull() }
        }.getOrNull() ?: defaults

        val langs = this.getApiProviderLangSettings()
        val hasUniversal = langs.contains(AllLanguagesName)
        val allApis = apis.filter { api ->
            (hasUniversal || langs.contains(api.lang)) && (api.hasMainPage || !hasHomePageIsRequired)
        }
        return if (currentPrefMedia.isEmpty()) {
            allApis
        } else {
            allApis.filter { api -> api.supportedTypes.any { currentPrefMedia.contains(it.ordinal) } }
        }
    }

    fun Context.filterSearchResultByFilmQuality(data: List<SearchResponse>): List<SearchResponse> = data

    fun Context.filterHomePageListByFilmQuality(data: HomePageList): HomePageList = data
}
