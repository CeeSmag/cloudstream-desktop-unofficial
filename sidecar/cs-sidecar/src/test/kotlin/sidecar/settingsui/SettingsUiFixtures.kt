package sidecar.settingsui

import android.content.Context
import android.os.DesktopMainThread
import com.lagradost.cloudstream3.plugins.Plugin
import com.lagradost.common.storage.DesktopDataStore
import sidecar.PrefStore
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.zip.InflaterInputStream

/** A made-up plugin whose settings are [settings]. */
internal fun pluginWith(settings: (Context) -> Unit): Plugin =
    object : Plugin() {
        override fun load(context: Context) = Unit
    }.apply { openSettings = settings }

internal class MemoryPrefStore : PrefStore {
    val writes = ConcurrentHashMap<String, String>()
    override fun read(storageKey: String): String? = writes[storageKey]
    override fun write(storageKey: String, json: String) { writes[storageKey] = json }
    override fun remove(storageKey: String) { writes.remove(storageKey) }
}

/** The picture's colours as `0xAARRGGBB`, row by row. */
internal fun EncodedFrame.colors(): List<Int> {
    val bytes = InflaterInputStream(Base64.getDecoder().decode(zlibRgbaBase64).inputStream()).use { it.readBytes() }
    check(bytes.size == width * height * 4) { "${bytes.size} bytes for $width x $height" }
    return List(width * height) { at ->
        val (red, green, blue, alpha) = List(4) { bytes[at * 4 + it].toInt() and 0xFF }
        (alpha shl 24) or (red shl 16) or (green shl 8) or blue
    }
}

/** The colour at a place of the screen, not of the picture. */
internal fun EncodedFrame.colorAt(screenX: Int, screenY: Int): Int = colors()[(screenY - y) * width + (screenX - x)]

/** An open settings screen, used as the app does: clicks, keys, and looking again until something is there. */
internal class OpenSettings(
    settings: (Context) -> Unit,
    firstWindowMillis: Long = 8_000L,
    showsPages: Boolean = false,
) : AutoCloseable {
    val store = MemoryPrefStore()
    val session = PluginSettingsUiSession(prefStore = store, firstWindowMillis = firstWindowMillis)

    /** Said once each, so whichever answer they came with. */
    val orders = mutableListOf<Map<String, Any?>>()
    var offeredAddress: String? = null
        private set
    var hasAskedForClipboard = false
        private set
    var picture: EncodedFrame? = null
        private set
    var last: SettingsUiUpdate = seen(session.open(pluginWith(settings), NAME, WIDTH, HEIGHT, 1f, showsPages))
        private set

    private fun seen(update: SettingsUiUpdate) = update.also {
        orders += it.pages
        offeredAddress = it.externalUrl ?: offeredAddress
        hasAskedForClipboard = hasAskedForClipboard || it.wantsClipboard
        picture = it.frame ?: picture
    }

    fun send(input: SettingsUiInput): SettingsUiUpdate = seen(session.input(last.sessionId, input)).also { last = it }
    fun poll(): SettingsUiUpdate = seen(session.poll(last.sessionId)).also { last = it }

    fun click(x: Float, y: Float): SettingsUiUpdate {
        send(SettingsUiInput(kind = "pointer_down", x = x, y = y))
        return send(SettingsUiInput(kind = "pointer_up", x = x, y = y))
    }

    /** Looks again until [wanted] is seen; the last answer when that never happens. */
    fun until(wanted: (SettingsUiUpdate) -> Boolean): SettingsUiUpdate {
        val end = System.nanoTime() + 5_000_000_000L
        while (!wanted(last) && System.nanoTime() < end) {
            Thread.sleep(10)
            poll()
        }
        return last
    }

    /** The first window, which a busy PC shows after the opening was answered. */
    fun untilShown(): OpenSettings = apply { until { it.mode != "waiting" } }

    /**
     * Waits for everything sent so far: done, drawn, and in the answers. A call waits only a moment for the main
     * thread, so its own answer can be one from before that.
     */
    fun settle(): SettingsUiUpdate {
        DesktopMainThread.call({ }, SETTLE_MILLIS)
        poll()
        poll()
        return until { it.mode != "waiting" }
    }

    override fun close() {
        session.shutdown()
        DesktopDataStore.rawKeyCache.keys.filter { it.startsWith("${NAME}_") }.forEach(DesktopDataStore.rawKeyCache::remove)
    }

    companion object {
        const val NAME = "ExampleTube"
        const val WIDTH = 400
        const val HEIGHT = 320
        private const val SETTLE_MILLIS = 10_000L
    }
}
