/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/CloudStreamApp.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Removed Coil SingletonImageLoader.Factory, Android BuildConfig, and ExceptionHandler/exitProcess(1).
 * - context falls back to DesktopContextProvider.context so plugins always see a valid desktop Context.
 * - openBrowser overloads are safe no-ops (plugins must never launch host OS browsers from the sidecar).
 * - All key/value helpers delegate to DataStore (honouring folder/path isolation) backed by DesktopDataStore.
 */
package com.lagradost.cloudstream3

import android.app.Activity
import android.app.Application
import android.content.Context
import android.content.ContextWrapper
import android.content.DesktopContextProvider
import androidx.fragment.app.Fragment
import com.lagradost.cloudstream3.utils.DataStore.getKey
import com.lagradost.cloudstream3.utils.DataStore.getKeys
import com.lagradost.cloudstream3.utils.DataStore.removeKey
import com.lagradost.cloudstream3.utils.DataStore.removeKeys
import com.lagradost.cloudstream3.utils.DataStore.setKey
import java.lang.ref.WeakReference

class CloudStreamApp : Application() {

    public override fun attachBaseContext(base: Context?) {
        super.attachBaseContext(base)
        context = base
    }

    companion object {

        /** Use to get Activity from Context. */
        tailrec fun Context?.getActivity(): Activity? {
            val ctx = this ?: return null
            return when (ctx) {
                is Activity -> ctx
                is ContextWrapper -> ctx.baseContext.getActivity()
                else -> null
            }
        }

        private var _context: WeakReference<Context>? = null

        @JvmStatic
        var context: Context?
            get() = _context?.get() ?: DesktopContextProvider.context
            private set(value) {
                _context = if (value == null) null else WeakReference(value)
            }

        @JvmStatic
        fun <T : Any> getKeyClass(path: String, valueType: Class<T>): T? {
            return context?.getKey(path, valueType)
        }

        @JvmStatic
        fun <T : Any> setKeyClass(path: String, value: T) {
            context?.setKey(path, value)
        }

        @JvmStatic
        fun removeKeys(folder: String): Int? {
            return context?.removeKeys(folder)
        }

        @JvmStatic
        fun <T> setKey(path: String, value: T) {
            context?.setKey(path, value)
        }

        @JvmStatic
        fun <T> setKey(folder: String, path: String, value: T) {
            context?.setKey(folder, path, value)
        }

        inline fun <reified T : Any> getKey(path: String, defVal: T?): T? {
            return context?.getKey(path, defVal)
        }

        inline fun <reified T : Any> getKey(path: String): T? {
            return context?.getKey(path)
        }

        inline fun <reified T : Any> getKey(folder: String, path: String): T? {
            return context?.getKey(folder, path)
        }

        inline fun <reified T : Any> getKey(folder: String, path: String, defVal: T?): T? {
            return context?.getKey(folder, path, defVal)
        }

        @JvmStatic
        fun getKeys(folder: String): List<String>? {
            return context?.getKeys(folder)
        }

        @JvmStatic
        fun removeKey(folder: String, path: String) {
            context?.removeKey(folder, path)
        }

        @JvmStatic
        fun removeKey(path: String) {
            context?.removeKey(path)
        }

        /** Safe no-op on desktop sidecar: plugins must not launch host OS browsers directly. */
        @JvmStatic
        @JvmOverloads
        fun openBrowser(url: String, fallbackWebView: Boolean = false, fragment: Fragment? = null) {
            sidecar.SidecarLog.debug { "ignored plugin openBrowser request (fallbackWebView=$fallbackWebView)" }
        }

        /** Safe no-op on desktop sidecar: plugins must not launch host OS browsers directly. */
        @JvmStatic
        fun openBrowser(url: String, activity: Activity?) {
            openBrowser(url, fallbackWebView = false, fragment = null)
        }
    }
}
