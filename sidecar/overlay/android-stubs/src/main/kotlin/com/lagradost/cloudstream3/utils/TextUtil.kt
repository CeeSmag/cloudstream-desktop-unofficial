/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/utils/TextUtil.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Preserves UiText sealed hierarchy and all txt(...) overloads from pinned android-stubs.
 * - Adds recursive UiText argument formatting, TextView.setText(UiText?), TextView.setTextHtml(UiText?),
 *   and Compose $stable fields.
 */
package com.lagradost.cloudstream3.utils

import android.content.Context
import android.util.Log
import android.view.View
import android.widget.TextView

sealed class UiText {
    companion object {
        const val TAG = "UiText"

        @JvmField
        val `$stable`: Int = 0
    }

    data class DynamicString(val value: String) : UiText() {
        override fun toString(): String = value

        override fun equals(other: Any?): Boolean {
            if (other !is DynamicString) return false
            return this.value == other.value
        }

        override fun hashCode(): Int = value.hashCode()

        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    class StringResource(
        val resId: Int,
        val args: List<Any>,
    ) : UiText() {
        override fun toString(): String =
            "resId = $resId\nargs = ${args.map { "(${it::class} = $it)" }}"

        override fun equals(other: Any?): Boolean {
            if (other !is StringResource) return false
            return this.resId == other.resId && this.args == other.args
        }

        override fun hashCode(): Int {
            var result = resId
            result = 31 * result + args.hashCode()
            return result
        }

        companion object {
            @JvmField
            val `$stable`: Int = 0
        }
    }

    fun asStringNull(context: Context?): String? {
        return try {
            asString(context ?: return null)
        } catch (e: Exception) {
            Log.e(TAG, "Got invalid data from $this: ${e.message}")
            null
        }
    }

    fun asString(context: Context): String {
        return when (this) {
            is DynamicString -> value
            is StringResource -> {
                val str = context.getString(resId)
                if (args.isEmpty()) {
                    str
                } else {
                    str.format(
                        *args.map {
                            when (it) {
                                is UiText -> it.asString(context)
                                else -> it
                            }
                        }.toTypedArray(),
                    )
                }
            }
        }
    }
}

fun txt(value: String): UiText = UiText.DynamicString(value)

@JvmName("txtNull")
fun txt(value: String?): UiText? = value?.let { UiText.DynamicString(it) }

fun txt(resId: Int, vararg args: Any): UiText =
    UiText.StringResource(resId, args.toList())

@JvmName("txtNull")
fun txt(resId: Int?, vararg args: Any?): UiText? {
    if (resId == null || args.any { it == null }) return null
    return UiText.StringResource(resId, args.filterNotNull())
}

fun TextView?.setText(text: UiText?) {
    if (this == null) return
    if (text == null) {
        this.visibility = View.GONE
    } else {
        val str = text.asStringNull(context) ?: text.toString()
        this.visibility = if (str.isBlank()) View.GONE else View.VISIBLE
        this.text = str
    }
}

fun TextView?.setTextHtml(text: UiText?) {
    if (this == null) return
    if (text == null) {
        this.visibility = View.GONE
    } else {
        val str = text.asStringNull(context) ?: text.toString()
        this.visibility = if (str.isBlank()) View.GONE else View.VISIBLE
        this.text = str
    }
}
