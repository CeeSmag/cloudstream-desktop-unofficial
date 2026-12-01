/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/ui/library/LibraryViewModel.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Extracted ListSorting enum and LAST_SYNC_API_KEY without Android ViewModel/LiveData UI code.
 * - Replaced Android R.string resource IDs with distinct integer IDs.
 */
package com.lagradost.cloudstream3.ui.library

enum class ListSorting(val stringRes: Int) {
    Query(0),
    RatingHigh(1),
    RatingLow(2),
    UpdatedNew(3),
    UpdatedOld(4),
    AlphabeticalA(5),
    AlphabeticalZ(6),
    ReleaseDateNew(7),
    ReleaseDateOld(8),
}

const val LAST_SYNC_API_KEY = "last_sync_api"
