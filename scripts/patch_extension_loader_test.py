"""Tests of scripts/patch_extension_loader.py (run: python -m unittest discover -s scripts -p "*_test.py")."""

import pathlib
import tempfile
import unittest

from patch_extension_loader import EXTRACTOR_DEDUPE_UPSTREAM, LOADER, PATCHES, TRUST_UPSTREAM, apply, patch

# The converted-jar lines of transpileOrVerify / clearFailedMarker, as upstream has them.
TRANSPILE_UPSTREAM = """\
            failedDexCache.remove(baseName)
        var jarToLoad = jarFile
                    secureJar.exists() && secureJar.lastModified() >= jarFile.lastModified() &&
                    AppLogger.i("[PluginLoader] Securing Native JVM JAR: ${jarFile.name}...")
                    PluginBytecodeTransformer.transform(targetToSecurify)
                val isFailedMarkerPresent = failedMarker.exists() || legacyFailedMarker.exists()
                    failedDexCache.remove(baseName)
                } else if (isFailedMarkerPresent || failedDexCache.contains(baseName)) {
                val isCacheValid = !forceRetry && convertedJar.exists() && convertedJar.lastModified() >= jarFile.lastModified() &&
                        val isFailed = failedMarker.exists() || legacyFailedMarker.exists() || failedDexCache.contains(baseName)
                        if (forceRetry || !convertedJar.exists() || convertedJar.lastModified() < jarFile.lastModified() || !checkJarHasTransformerVersion(convertedJar)) {
                            var translationSucceeded = false
                                if (convertedJar.exists() && checkJarHasTransformerVersion(convertedJar) && t is java.io.IOException) {
                                    AppLogger.w("[PluginLoader] Could not overwrite ${convertedJar.name} during DEX translation (${t.message}). Reusing existing valid transformed JAR.")
                                        failedMarker.createNewFile()
                                    failedDexCache.add(baseName)
                                    failedMarker.createNewFile()
                                failedDexCache.add(baseName)
                                PluginBytecodeTransformer.transform(convertedJar)
"""

UPSTREAM = TRANSPILE_UPSTREAM + """
        if (ver == "2") reuse()
        if (pluginInstance is Plugin) {
            pluginInstance.resources = pluginContext.resources
            pluginInstance.load(pluginContext)
        }
            synchronized(com.lagradost.cloudstream3.utils.extractorApis) {
""" + EXTRACTOR_DEDUPE_UPSTREAM + """            }
""" + TRUST_UPSTREAM


class ApplyTest(unittest.TestCase):
    def test_every_patch_applies_to_upstream_text(self):
        text, report = apply(UPSTREAM)
        for _what, old, new in PATCHES:
            self.assertIn(new, text)
            self.assertNotIn(old, text.replace(new, ""))
        self.assertEqual(len(report), len(PATCHES))
        self.assertTrue(all(line.startswith("patched:") for line in report))

    def test_applying_twice_changes_nothing(self):
        once, _ = apply(UPSTREAM)
        twice, report = apply(once)
        self.assertEqual(once, twice)
        self.assertTrue(all(line.startswith("already patched:") for line in report))

    def test_missing_anchor_stops_the_build(self):
        with self.assertRaises(SystemExit) as raised:
            apply(UPSTREAM.replace("pluginInstance.resources = pluginContext.resources", "x = 1"))
        self.assertIn("plugin assets", str(raised.exception))

    def test_extractors_are_no_longer_deduplicated_by_name(self):
        text, _ = apply(UPSTREAM)
        self.assertNotIn("val uniqueKey = ext.name", text)
        self.assertIn("ExtractorDedupe.dropRepeated(com.lagradost.cloudstream3.utils.extractorApis)", text)
        self.assertIn("synchronized(com.lagradost.cloudstream3.utils.extractorApis) {", text)

    def test_no_list_says_which_plugin_is_trusted(self):
        text, _ = apply(UPSTREAM)
        self.assertNotIn("isTrusted(", text)
        self.assertNotIn("addTrusted(", text)
        self.assertIn("val isPluginTrusted = forceBypassSecurity", text)

    def test_a_changed_dedupe_block_stops_the_build(self):
        with self.assertRaises(SystemExit) as raised:
            apply(UPSTREAM.replace("val uniqueKey = ext.name", "val uniqueKey = ext.mainUrl"))
        self.assertIn("extractor de-duplication", str(raised.exception))

    def test_converted_jar_reuse_follows_the_plugin_bytes(self):
        text, _ = apply(UPSTREAM)
        self.assertNotIn("lastModified()", text)
        self.assertNotIn("failedMarker.createNewFile()", text)
        self.assertNotIn("failedDexCache.add(baseName)", text)
        self.assertIn("val sourceDigest = PluginJarStamp.digestOf(jarFile)", text)
        self.assertIn("PluginJarStamp.record(convertedJar, sourceDigest)", text)
        self.assertIn("PluginJarStamp.record(targetToSecurify, sourceDigest)", text)
        self.assertEqual(text.count("PluginJarStamp.forgetFailures(failedDexCache, baseName)"), 2)
        forget = text.index("PluginJarStamp.forget(convertedJar)")
        self.assertLess(forget, text.index("PluginJarStamp.record(convertedJar, sourceDigest)"))

    def test_a_repeated_anchor_with_another_count_stops_the_build(self):
        with self.assertRaises(SystemExit) as raised:
            apply(UPSTREAM.replace("                                        failedMarker.createNewFile()\n", "", 1))
        self.assertIn("failure marker writes", str(raised.exception))

    def test_an_anchor_found_twice_stops_the_build(self):
        with self.assertRaises(SystemExit) as raised:
            apply(UPSTREAM + 'if (ver == "2") again()\n')
        self.assertIn("cache version check", str(raised.exception))


class PatchFileTest(unittest.TestCase):
    def test_patches_the_loader_in_a_repo(self):
        with tempfile.TemporaryDirectory() as root:
            path = pathlib.Path(root) / LOADER
            path.parent.mkdir(parents=True)
            path.write_text(UPSTREAM, encoding="utf-8")
            patch(pathlib.Path(root))
            self.assertIn("PluginAssets.resourcesFor", path.read_text(encoding="utf-8"))

    def test_missing_loader_stops_the_build(self):
        with tempfile.TemporaryDirectory() as root:
            with self.assertRaises(SystemExit):
                patch(pathlib.Path(root))


if __name__ == "__main__":
    unittest.main()
