/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/ui/settings/extensions/ExtensionsViewModel.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Extracted RepositoryData (with all 4 official fields and both 2-arg & 3-arg constructors)
 *   and REPOSITORIES_KEY without Android ViewModel/LiveData UI classes.
 */
package com.lagradost.cloudstream3.ui.settings.extensions

import com.fasterxml.jackson.annotation.JsonProperty

const val REPOSITORIES_KEY = "REPOSITORIES_KEY"

/** A repository the user subscribed to; matches official CloudStream binary shape. */
data class RepositoryData(
    @JsonProperty("iconUrl") val iconUrl: String?,
    @JsonProperty("name") val name: String,
    @JsonProperty("url") val url: String,
    @JsonProperty("description") val description: String? = null,
) {
    constructor(name: String, url: String) : this(
        iconUrl = null,
        name = name,
        url = url,
        description = null,
    )

    constructor(iconUrl: String?, name: String, url: String) : this(
        iconUrl = iconUrl,
        name = name,
        url = url,
        description = null,
    )

    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}
