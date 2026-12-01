/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/utils/DataStore.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Replaced AndroidX KTX SharedPreferences.edit lambdas with standard SharedPreferences.Editor calls.
 * - Removed System.gc() in Editor.apply().
 * - Preserved non-Context DataStore.setKey/getKey/removeKey compatibility overloads from the pinned
 *   desktop client, unified onto CloudStreamApp.context (DesktopSharedPreferences -> DesktopDataStore)
 *   so there is no split shared_prefs.json store.
 */
package com.lagradost.cloudstream3.utils

import android.content.Context
import android.content.SharedPreferences
import androidx.preference.PreferenceManager
import com.lagradost.cloudstream3.CloudStreamApp
import com.lagradost.cloudstream3.CloudStreamApp.Companion.getKeyClass
import com.lagradost.cloudstream3.CloudStreamApp.Companion.removeKey
import com.lagradost.cloudstream3.CloudStreamApp.Companion.setKeyClass
import com.lagradost.cloudstream3.InternalAPI
import com.lagradost.cloudstream3.mvvm.logError
import com.lagradost.cloudstream3.utils.AppUtils.parseJson
import com.lagradost.cloudstream3.utils.AppUtils.toJsonLiteral
import com.lagradost.common.storage.DesktopDataStore
import kotlin.reflect.KClass
import kotlin.reflect.KProperty

/** Used to display metadata about downloads and resume watching */
const val DOWNLOAD_HEADER_CACHE = "download_header_cache"
const val DOWNLOAD_HEADER_CACHE_BACKUP = "BACKUP_download_header_cache"

const val DOWNLOAD_EPISODE_CACHE = "download_episode_cache"
const val DOWNLOAD_EPISODE_CACHE_BACKUP = "BACKUP_download_episode_cache"
const val VIDEO_PLAYER_BRIGHTNESS = "video_player_alpha_key"
const val USER_SELECTED_HOMEPAGE_API = "home_api_used"
const val USER_PROVIDER_API = "user_custom_sites"
const val PREFERENCES_NAME = "rebuild_preference"

class PreferenceDelegate<T : Any>(
    val key: String,
    val default: T,
) {
    private val klass: KClass<out T> = default::class

    @Volatile
    private var cache: T? = null

    operator fun getValue(self: Any?, property: KProperty<*>): T =
        cache ?: getKeyClass(key, klass.java).also { newCache -> cache = newCache } ?: default

    operator fun setValue(
        self: Any?,
        property: KProperty<*>,
        t: T?,
    ) {
        cache = t
        if (t == null) {
            removeKey(key)
        } else {
            setKeyClass(key, t)
        }
    }

    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

/** When inserting many keys use this function, because apply for every key is expensive. */
data class Editor(
    val editor: SharedPreferences.Editor,
) {
    /** Always remember to call apply after */
    fun <T> setKeyRaw(path: String, value: T) {
        @Suppress("UNCHECKED_CAST")
        if (isStringSet(value)) {
            editor.putStringSet(path, value as Set<String>)
        } else {
            when (value) {
                is Boolean -> editor.putBoolean(path, value)
                is Int -> editor.putInt(path, value)
                is String -> editor.putString(path, value)
                is Float -> editor.putFloat(path, value)
                is Long -> editor.putLong(path, value)
            }
        }
    }

    private fun isStringSet(value: Any?): Boolean {
        if (value is Set<*>) {
            return value.filterIsInstance<String>().size == value.size
        }
        return false
    }

    fun apply() {
        editor.apply()
    }

    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

@OptIn(InternalAPI::class)
object DataStore {
    const val PREFERENCES_NAME = "rebuild_preference"

    @JvmField
    val `$stable`: Int = 0

    @Deprecated(
        "Please do not use the mapper version from DataStore. Preferably use methods from AppUtils " +
            "to parse JSON. However, you can use the stable-API version of the mapper at " +
            "com.lagradost.cloudstream3.mapper to access the mapper directly if necessary.",
        level = DeprecationLevel.WARNING,
        replaceWith = ReplaceWith("com.lagradost.cloudstream3.mapper"),
    )
    val mapper = com.lagradost.cloudstream3.mapper

    private val storeInitLock = Any()

    @Volatile
    private var storeInitAttempted = false

    private fun ensureStoreReady() {
        if (!DesktopDataStore.isPreCacheLoaded && !DesktopDataStore.isWorkerMode && !storeInitAttempted) {
            synchronized(storeInitLock) {
                if (!DesktopDataStore.isPreCacheLoaded && !DesktopDataStore.isWorkerMode && !storeInitAttempted) {
                    storeInitAttempted = true
                    DesktopDataStore.init()
                }
            }
        }
    }

    private fun getPreferences(context: Context): SharedPreferences {
        ensureStoreReady()
        return context.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)
    }

    fun Context.getSharedPrefs(): SharedPreferences {
        return getPreferences(this)
    }

    fun getFolderName(folder: String, path: String): String {
        return "$folder/$path"
    }

    fun editor(context: Context, isEditingAppSettings: Boolean = false): Editor {
        val editor: SharedPreferences.Editor =
            if (isEditingAppSettings) {
                context.getDefaultSharedPrefs().edit()
            } else {
                context.getSharedPrefs().edit()
            }
        return Editor(editor)
    }

    fun Context.getDefaultSharedPrefs(): SharedPreferences {
        ensureStoreReady()
        return PreferenceManager.getDefaultSharedPreferences(this)
    }

    fun Context.getKeys(folder: String): List<String> {
        val fixedFolder = folder.trimEnd('/') + "/"
        return this.getSharedPrefs().all.keys.filter { it.startsWith(fixedFolder) }
    }

    fun Context.removeKey(folder: String, path: String) {
        removeKey(getFolderName(folder, path))
    }

    fun Context.containsKey(folder: String, path: String): Boolean {
        return containsKey(getFolderName(folder, path))
    }

    fun Context.containsKey(path: String): Boolean {
        val prefs = getSharedPrefs()
        return prefs.contains(path)
    }

    fun Context.removeKey(path: String) {
        try {
            val prefs = getSharedPrefs()
            if (prefs.contains(path)) {
                val editor = prefs.edit()
                editor.remove(path)
                editor.apply()
            }
        } catch (e: Exception) {
            logError(e)
        }
    }

    fun Context.removeKeys(folder: String): Int {
        val keys = getKeys("$folder/")
        return try {
            val editor = getSharedPrefs().edit()
            keys.forEach { value ->
                editor.remove(value)
            }
            editor.apply()
            keys.size
        } catch (e: Exception) {
            logError(e)
            0
        }
    }

    fun <T> Context.setKey(path: String, value: T) {
        try {
            val editor = getSharedPrefs().edit()
            if (value == null) {
                editor.remove(path)
            } else {
                editor.putString(path, value.toJsonLiteral())
            }
            editor.apply()
        } catch (e: Exception) {
            logError(e)
        }
    }

    fun <T : Any> Context.getKey(path: String, valueType: Class<T>): T? {
        return try {
            val json: String = getSharedPrefs().getString(path, null) ?: return null
            parseJson(json, valueType.kotlin)
        } catch (_: Exception) {
            null
        }
    }

    fun <T> Context.setKey(folder: String, path: String, value: T) {
        setKey(getFolderName(folder, path), value)
    }

    @Deprecated(
        message = "Use parseJson<T>(this) directly instead.",
        level = DeprecationLevel.WARNING,
        replaceWith = ReplaceWith(
            expression = "parseJson<T>(this)",
            imports = ["com.lagradost.cloudstream3.utils.AppUtils.parseJson"],
        ),
    )
    inline fun <reified T : Any> String.toKotlinObject(): T {
        return parseJson(this)
    }

    @Deprecated(
        message = "Use parseJson<T>(this) directly instead.",
        level = DeprecationLevel.WARNING,
        replaceWith = ReplaceWith(
            expression = "parseJson<T>(this)",
            imports = ["com.lagradost.cloudstream3.utils.AppUtils.parseJson"],
        ),
    )
    fun <T : Any> String.toKotlinObject(valueType: Class<T>): T {
        return parseJson(this, valueType.kotlin)
    }

    inline fun <reified T : Any> Context.getKey(path: String, defVal: T?): T? {
        return try {
            val json: String = getSharedPrefs().getString(path, null) ?: return defVal
            parseJson<T>(json)
        } catch (_: Exception) {
            null
        }
    }

    inline fun <reified T : Any> Context.getKey(path: String): T? {
        return getKey(path, null)
    }

    inline fun <reified T : Any> Context.getKey(folder: String, path: String): T? {
        return getKey(getFolderName(folder, path), null)
    }

    inline fun <reified T : Any> Context.getKey(folder: String, path: String, defVal: T?): T? {
        return getKey(getFolderName(folder, path), defVal) ?: defVal
    }

    // Compatibility overloads from the pinned desktop client (unified onto the same SharedPreferences store).

    fun <T> setKey(path: String, key: String, value: T) {
        CloudStreamApp.context?.setKey(path, key, value)
    }

    fun <T> setKey(key: String, value: T) {
        CloudStreamApp.context?.setKey(key, value)
    }

    inline fun <reified T : Any> getKey(path: String, key: String): T? {
        return CloudStreamApp.context?.getKey(path, key)
    }

    inline fun <reified T : Any> getKey(path: String, key: String, default: T): T {
        return CloudStreamApp.context?.getKey(path, key, default) ?: default
    }

    inline fun <reified T : Any> getKey(key: String): T? {
        return CloudStreamApp.context?.getKey(key)
    }

    inline fun <reified T : Any> getKey(key: String, default: T): T {
        return CloudStreamApp.context?.getKey(key, default) ?: default
    }

    fun removeKey(path: String, key: String) {
        CloudStreamApp.context?.removeKey(path, key)
    }

    fun removeKey(key: String) {
        CloudStreamApp.context?.removeKey(key)
    }
}
