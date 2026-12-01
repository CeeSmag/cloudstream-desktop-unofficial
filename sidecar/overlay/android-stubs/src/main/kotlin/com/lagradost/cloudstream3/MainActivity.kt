/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/MainActivity.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Preserves all pinned @JvmStatic companion Event instances required by plugins and tests.
 * - Adds lastError and deleteFileOnExit(File) helpers without Android Activity/Cast/Nav UI.
 */
package com.lagradost.cloudstream3

import com.lagradost.cloudstream3.utils.Event
import java.io.File

class MainActivity {
    companion object {
        @JvmField
        val `$stable`: Int = 0

        @JvmStatic
        val afterPluginsLoadedEvent = Event<Boolean>()

        @JvmStatic
        val mainPluginsLoadedEvent = Event<Boolean>()

        @JvmStatic
        val afterRepositoryLoadedEvent = Event<Boolean>()

        @JvmStatic
        val bookmarksUpdatedEvent = Event<Boolean>()

        @JvmStatic
        val reloadHomeEvent = Event<Boolean>()

        @JvmStatic
        val reloadLibraryEvent = Event<Boolean>()

        @JvmStatic
        val reloadAccountEvent = Event<Boolean>()

        @Volatile
        var lastError: String? = null

        @JvmStatic
        fun deleteFileOnExit(file: File) {
            runCatching { file.deleteOnExit() }
        }
    }
}
