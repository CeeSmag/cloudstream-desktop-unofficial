#!/usr/bin/env python3
"""After the sidecar overlay is applied, patch the pinned client's files where the overlay cannot.

ExtensionLoader.kt and DexConverter.java stay the reference files (they are large and change
upstream); these are the only lines we change, each checked: a patch applies to exactly one place,
is already applied, or stops the build.

1. Cache version: upstream accepts a cached plugin jar when ``ver == "2"``; our transformer writes
   ``ShadowUiTransform.VERSION``. Without this, MultiSource keeps an unremapped FlixProxy jar and
   fails with RequiresPermissionException, and new sandbox rewrites never reach cached jars.
2. Plugin assets: upstream gives every plugin the context's resources, which have no assets.
   CloudStream gives a ``requiresResources`` plugin Resources over its own archive; without that,
   plugins such as AssetSite fail on ``Resources.getAssets()`` when they read their bundled files.
3. Extractor de-duplication: upstream keeps one extractor per *name* after every plugin load, which
   drops 121 of the library's 311 (every mirror domain of Voe, DoodStream, MixDrop, StreamSB...), so
   ``loadExtractor`` finds nothing for links such as voe.sx (AnimeSiteC). ``ExtractorDedupe`` drops only
   a real repeat: same class, name and address.
4. Converted-jar reuse: upstream reuses a converted (or secured) jar when it is newer on disk than
   the plugin, and a failed-conversion marker by plugin name alone. A refused update puts the
   previous plugin back with its old modification time, so the refused version's jar (or marker)
   was used for it: the fallback failed at once and on every launch, and a manual revert ran the
   newer version. ``PluginJarStamp`` ties both to the SHA-256 of the plugin bytes being loaded.
5. Trust: upstream looks a plugin up in a list of trusted ones it keeps in the data folder, which
   plugins may write to. The app says with every load whether the plugin is trusted; only that
   counts, and no list is read or written (which took longer than the rest of a small plugin's load).
6. Conversion (DexConverter.java): one step of dex2jar takes time by the square of a method's size;
   ``LinearRemoveLocal`` gives the same result. The jar is written through a buffer.
"""
from __future__ import annotations

import pathlib
import sys

LOADER = pathlib.Path("plugin-runtime/src/main/kotlin/com/lagradost/runtime/loader/ExtensionLoader.kt")
CONVERTER = pathlib.Path("plugin-runtime/src/main/java/com/lagradost/runtime/dex/DexConverter.java")

EXTRACTOR_DEDUPE_UPSTREAM = """\
                // Deduplicate extractors by unique name
                val seenExtKeys = mutableSetOf<String>()
                val extsToKeep = mutableListOf<com.lagradost.cloudstream3.utils.ExtractorApi>()
                for (ext in com.lagradost.cloudstream3.utils.extractorApis.reversed()) {
                    val uniqueKey = ext.name
                    if (seenExtKeys.add(uniqueKey)) {
                        extsToKeep.add(ext)
                    }
                }
                com.lagradost.cloudstream3.utils.extractorApis.clear()
                com.lagradost.cloudstream3.utils.extractorApis.addAll(extsToKeep.reversed())
"""

TRUST_UPSTREAM = """\
        val isPluginTrusted = forceBypassSecurity || isTrusted(jarToLoad, finalInternalName, pluginClassName, nameFromManifest)
        if (forceBypassSecurity) {
            addTrusted(jarToLoad, finalInternalName, pluginClassName, nameFromManifest)
        }
"""

# (what it is, upstream text, our text)
PATCHES = [
    ("cache version check", 'ver == "2"', "ver == ShadowUiTransform.VERSION"),
    (
        "plugin assets",
        "pluginInstance.resources = pluginContext.resources",
        "pluginInstance.resources = com.lagradost.runtime.assets.PluginAssets.resourcesFor(pluginInstance, pluginContext)",
    ),
    (
        "extractor de-duplication",
        EXTRACTOR_DEDUPE_UPSTREAM,
        "                com.lagradost.runtime.loader.ExtractorDedupe.dropRepeated("
        "com.lagradost.cloudstream3.utils.extractorApis)\n",
    ),
    # 4. Converted-jar reuse follows the plugin's bytes (PluginJarStamp), not modification times.
    (
        "source digest",
        "        var jarToLoad = jarFile\n",
        "        var jarToLoad = jarFile\n"
        "        val sourceDigest = PluginJarStamp.digestOf(jarFile)\n",
    ),
    (
        "secured jar reuse",
        "secureJar.exists() && secureJar.lastModified() >= jarFile.lastModified() &&",
        "secureJar.exists() && PluginJarStamp.matches(secureJar, sourceDigest) &&",
    ),
    (
        "secured jar rewrite",
        '                    AppLogger.i("[PluginLoader] Securing Native JVM JAR: ${jarFile.name}...")\n',
        '                    AppLogger.i("[PluginLoader] Securing Native JVM JAR: ${jarFile.name}...")\n'
        "                    PluginJarStamp.forget(secureJar)\n",
    ),
    (
        "secured jar stamp",
        "                    PluginBytecodeTransformer.transform(targetToSecurify)\n",
        "                    PluginBytecodeTransformer.transform(targetToSecurify)\n"
        "                    PluginJarStamp.record(targetToSecurify, sourceDigest)\n",
    ),
    (
        "converted jar reuse",
        "convertedJar.exists() && convertedJar.lastModified() >= jarFile.lastModified() &&",
        "convertedJar.exists() && PluginJarStamp.matches(convertedJar, sourceDigest) &&",
    ),
    (
        "converted jar re-check",
        "convertedJar.lastModified() < jarFile.lastModified()",
        "!PluginJarStamp.matches(convertedJar, sourceDigest)",
    ),
    (
        "converted jar rewrite",
        "                            var translationSucceeded = false\n",
        "                            var translationSucceeded = false\n"
        "                            val sameSourceBefore = PluginJarStamp.matches(convertedJar, sourceDigest)\n"
        "                            PluginJarStamp.forget(convertedJar)\n",
    ),
    (
        "locked jar reuse",
        "if (convertedJar.exists() && checkJarHasTransformerVersion(convertedJar) && t is java.io.IOException) {",
        "if (sameSourceBefore && convertedJar.exists() && checkJarHasTransformerVersion(convertedJar) && t is java.io.IOException) {",
    ),
    (
        "locked jar stamp",
        'Reusing existing valid transformed JAR.")\n',
        'Reusing existing valid transformed JAR.")\n'
        "                                    PluginJarStamp.record(convertedJar, sourceDigest)\n",
    ),
    (
        "converted jar stamp",
        "                                PluginBytecodeTransformer.transform(convertedJar)\n",
        "                                PluginBytecodeTransformer.transform(convertedJar)\n"
        "                                PluginJarStamp.record(convertedJar, sourceDigest)\n",
    ),
    (
        "failure marker check",
        "val isFailedMarkerPresent = failedMarker.exists() || legacyFailedMarker.exists()",
        "val isFailedMarkerPresent = PluginJarStamp.failureApplies(failedMarker, sourceDigest) || "
        "PluginJarStamp.failureApplies(legacyFailedMarker, sourceDigest)",
    ),
    (
        "failure marker re-check",
        "val isFailed = failedMarker.exists() || legacyFailedMarker.exists() || failedDexCache.contains(baseName)",
        "val isFailed = PluginJarStamp.failureApplies(failedMarker, sourceDigest) || "
        "PluginJarStamp.failureApplies(legacyFailedMarker, sourceDigest) || "
        "failedDexCache.contains(PluginJarStamp.failureKey(baseName, sourceDigest))",
    ),
    (
        "failure set check",
        "} else if (isFailedMarkerPresent || failedDexCache.contains(baseName)) {",
        "} else if (isFailedMarkerPresent || failedDexCache.contains(PluginJarStamp.failureKey(baseName, sourceDigest))) {",
    ),
    (
        "failure set writes",
        "failedDexCache.add(baseName)",
        "failedDexCache.add(PluginJarStamp.failureKey(baseName, sourceDigest))",
    ),
    (
        "failure set clears",
        "failedDexCache.remove(baseName)",
        "PluginJarStamp.forgetFailures(failedDexCache, baseName)",
    ),
    (
        "failure marker writes",
        "failedMarker.createNewFile()",
        "PluginJarStamp.recordFailure(failedMarker, sourceDigest)",
    ),
    ("trust", TRUST_UPSTREAM, "        val isPluginTrusted = forceBypassSecurity // the app's answer for this load\n"),
]

CONVERTER_PATCHES = [
    ("copy removal step", "removeLocal = new RemoveLocalFromSSA();", "removeLocal = new LinearRemoveLocal();"),
    ("its import", "import com.googlecode.dex2jar.ir.ts.RemoveLocalFromSSA;\n", ""),
    (
        "buffered output",
        "new ZipOutputStream(new FileOutputStream(tmp))",
        "new ZipOutputStream(new java.io.BufferedOutputStream(new FileOutputStream(tmp), 1 << 16))",
    ),
]

# Upstream text that appears more than once and is patched everywhere (default: exactly once).
EXPECTED_COUNTS = {"failure marker writes": 2, "failure set writes": 2, "failure set clears": 2}


def apply(text: str, patches: list[tuple[str, str, str]] = PATCHES) -> tuple[str, list[str]]:
    """Returns the patched text and one line per patch; raises SystemExit when one cannot apply."""
    report = []
    for what, old, new in patches:
        if new in text if new else old not in text:
            report.append(f"already patched: {what}")
            continue
        expected = EXPECTED_COUNTS.get(what, 1)
        count = text.count(old)
        if count != expected:
            raise SystemExit(f"{what}: expected {old!r} {expected} time(s), found {count}")
        text = text.replace(old, new)
        report.append(f"patched: {what}")
    return text, report


def patch(repo: pathlib.Path) -> None:
    for name, patches in ((LOADER, PATCHES), (CONVERTER, CONVERTER_PATCHES)):
        path = repo / name
        if not path.is_file():
            raise SystemExit(f"missing {path}")
        text, report = apply(path.read_text(encoding="utf-8"), patches)
        path.write_text(text, encoding="utf-8")
        for line in report:
            print(f"{line} ({path})")


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit(f"usage: {sys.argv[0]} <sidecar-repo-root>")
    patch(pathlib.Path(sys.argv[1]))


if __name__ == "__main__":
    main()
