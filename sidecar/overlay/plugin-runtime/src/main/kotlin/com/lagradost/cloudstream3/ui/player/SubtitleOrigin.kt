/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/ui/player/PlayerSubtitleHelper.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Extracted SubtitleStatus, SubtitleOrigin, and SubtitleData without Media3/Android UI dependencies.
 */
package com.lagradost.cloudstream3.ui.player

import com.fasterxml.jackson.annotation.JsonIgnore
import com.lagradost.cloudstream3.utils.SubtitleHelper.fromLanguageToTagIETF

enum class SubtitleStatus {
    IS_ACTIVE,
    REQUIRES_RELOAD,
    NOT_FOUND,
}

enum class SubtitleOrigin {
    URL,
    DOWNLOADED_FILE,
    EMBEDDED_IN_VIDEO,
}

data class SubtitleData(
    val originalName: String,
    val nameSuffix: String,
    val url: String,
    val origin: SubtitleOrigin,
    val mimeType: String,
    val headers: Map<String, String>,
    val languageCode: String?,
) {
    val name: String
        get() = if (nameSuffix.isBlank()) originalName else "$originalName $nameSuffix"

    @JsonIgnore
    fun getId(): String {
        return if (origin == SubtitleOrigin.EMBEDDED_IN_VIDEO) url else "$url|$name"
    }

    @Suppress("FunctionName")
    fun getIETF_tag(): String? = languageCode?.let { fromLanguageToTagIETF(it) }

    fun matchesLanguageCode(langCode: String): Boolean = getIETF_tag() == langCode

    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}
