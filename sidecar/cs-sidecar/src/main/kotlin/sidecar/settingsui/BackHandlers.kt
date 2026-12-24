package sidecar.settingsui

/** The `BackHandler`s of the Compose content that is shown now. Main thread only. */
internal object BackHandlers {
    class Entry {
        var enabled = true
        var onBack: () -> Unit = {}
    }

    private val entries = ArrayList<Entry>()

    fun add(entry: Entry) {
        entries += entry
    }

    fun remove(entry: Entry) {
        entries -= entry
    }

    /** Runs the newest enabled one; `false` when there is none. */
    fun goBack(): Boolean {
        val entry = entries.lastOrNull { it.enabled } ?: return false
        entry.onBack()
        return true
    }

    fun clear() = entries.clear()
}
