/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/ui/player/PlayerSubtitleHelper.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Extracted SubtitleOrigin and SubtitleStatus enums without Media3/Android UI dependencies.
 */
package com.lagradost.cloudstream3.ui.player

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
