package com.lagradost.runtime.loader

import com.lagradost.cloudstream3.utils.ExtractorApi

/**
 * Drops extractors that were registered twice, after a plugin loads (wired into the pinned
 * `ExtensionLoader.kt` by `scripts/patch_extension_loader.py`).
 *
 * Upstream de-duplicated by [ExtractorApi.name] alone. The library registers one extractor per
 * domain, and many share a name: `Voe` for voe.sx and three mirrors, `DoodStream` for 21 domains,
 * `StreamSB` for 19 (121 of the 311 built-in extractors). Keeping one per name left `loadExtractor`
 * nothing to match those links with, so plugins such as AnimeSiteC found no streams on voe.sx. The
 * official app keeps every registration; here an entry goes only when the same class registered the
 * same name and address again, which no link could tell apart (the later one wins, as in
 * `loadExtractor`).
 */
object ExtractorDedupe {

    /** What makes two registrations the same extractor. */
    fun identity(extractor: ExtractorApi): String =
        extractor.javaClass.name + "\u0000" + extractor.name + "\u0000" + extractor.mainUrl

    /** [dropRepeated] for the extractor list. */
    fun dropRepeated(extractors: MutableList<ExtractorApi>) = dropRepeated(extractors, ::identity)

    /**
     * Removes every entry whose [key] a later entry also has, keeping the order of the rest.
     * Runs under the list's own monitor (the one `AtomicMutableList` locks on), and leaves the
     * list untouched when nothing repeats, so readers never see it shrink for nothing.
     */
    fun <T> dropRepeated(items: MutableList<T>, key: (T) -> String) {
        synchronized(items) {
            val seen = HashSet<String>()
            val kept = ArrayList<T>(items.size)
            for (index in items.indices.reversed()) {
                val item = items[index]
                if (seen.add(key(item))) kept.add(item)
            }
            if (kept.size == items.size) return
            kept.reverse()
            items.clear()
            items.addAll(kept)
        }
    }
}
