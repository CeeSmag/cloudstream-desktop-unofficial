package sidecar.settingsui

import com.lagradost.common.storage.DesktopDataStore
import sidecar.PrefStore
import sidecar.SidecarLog

/**
 * What a plugin changed in its stored settings since the screen opened. All of them are loaded first: in
 * a new process they come into memory one by one as the plugin reads them, and each looked like a change.
 */
internal class PrefChanges(private val store: PrefStore) {
    private val before: Map<String, String>

    init {
        saved(store::loadAll)
        before = HashMap(DesktopDataStore.rawKeyCache)
    }

    fun any(): Boolean = DesktopDataStore.rawKeyCache.let { now -> now.size != before.size || now.any { (key, value) -> before[key] != value } }

    /** Writes the changes to the disk before the app reloads or stops this plugin; answers whether there were any. */
    fun write(): Boolean {
        val now = HashMap(DesktopDataStore.rawKeyCache)
        val changed = now.filter { (key, value) -> before[key] != value }
        val removed = before.keys - now.keys
        changed.forEach { (key, value) -> saved { store.write(key, value) } }
        removed.forEach { key -> saved { store.remove(key) } }
        return changed.isNotEmpty() || removed.isNotEmpty()
    }

    /** One setting that cannot be read or written must not keep the others from it. */
    private fun saved(use: () -> Unit) {
        runCatching(use).onFailure { SidecarLog.warn("a plugin's setting could not be read or saved: ${it.javaClass.simpleName}") }
    }
}
