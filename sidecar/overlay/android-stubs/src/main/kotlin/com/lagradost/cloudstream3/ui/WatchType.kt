/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/ui/WatchType.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Replaced Android R.string / R.drawable resource IDs with distinct stable integer IDs so
 *   enum grouping by stringRes preserves distinct buckets without requiring an Android R class.
 */
package com.lagradost.cloudstream3.ui

enum class WatchType(val internalId: Int, val stringRes: Int, val iconRes: Int) {
    WATCHING(0, 1, 1),
    COMPLETED(1, 2, 1),
    ONHOLD(2, 3, 1),
    DROPPED(3, 4, 1),
    PLANTOWATCH(4, 5, 1),
    NONE(5, 6, 2);

    companion object {
        fun fromInternalId(id: Int?): WatchType = entries.find { value -> value.internalId == id } ?: NONE
    }
}

enum class SyncWatchType(val internalId: Int, val stringRes: Int, val iconRes: Int) {
    NONE(-1, 6, 2),
    WATCHING(0, 1, 1),
    COMPLETED(1, 2, 1),
    ONHOLD(2, 3, 1),
    DROPPED(3, 4, 1),
    PLANTOWATCH(4, 5, 1),
    REWATCHING(5, 7, 1);

    companion object {
        fun fromInternalId(id: Int?): SyncWatchType = entries.find { value -> value.internalId == id } ?: NONE
    }
}
