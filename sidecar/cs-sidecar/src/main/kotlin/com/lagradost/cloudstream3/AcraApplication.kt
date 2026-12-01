/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/AcraApplication.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Kept @JvmStatic on non-inline companion members so both AcraApplication.Companion.getContext()
 *   and AcraApplication.getContext() resolve identically to the earlier stub while delegating every
 *   key/value operation directly to CloudStreamApp instead of no-ops.
 */
package com.lagradost.cloudstream3

import android.content.Context

/**
 * Deprecated alias for [CloudStreamApp] kept for binary compatibility with older plugins.
 */
class AcraApplication {
    companion object {
        @JvmField
        val `$stable`: Int = 0

        @JvmStatic
        val context: Context?
            get() = CloudStreamApp.context

        @JvmStatic
        fun removeKeys(folder: String): Int? =
            CloudStreamApp.removeKeys(folder)

        @JvmStatic
        fun removeKey(path: String) =
            CloudStreamApp.removeKey(path)

        @JvmStatic
        fun removeKey(folder: String, path: String) =
            CloudStreamApp.removeKey(folder, path)

        @JvmStatic
        fun <T> setKey(path: String, value: T) =
            CloudStreamApp.setKey(path, value)

        @JvmStatic
        fun <T> setKey(folder: String, path: String, value: T) =
            CloudStreamApp.setKey(folder, path, value)

        inline fun <reified T : Any> getKey(path: String, defVal: T?): T? =
            CloudStreamApp.getKey(path, defVal)

        inline fun <reified T : Any> getKey(path: String): T? =
            CloudStreamApp.getKey(path)

        inline fun <reified T : Any> getKey(folder: String, path: String): T? =
            CloudStreamApp.getKey(folder, path)

        inline fun <reified T : Any> getKey(folder: String, path: String, defVal: T?): T? =
            CloudStreamApp.getKey(folder, path, defVal)
    }
}
