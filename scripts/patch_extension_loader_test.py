"""Tests of scripts/patch_extension_loader.py (run: python -m unittest discover -s scripts -p "*_test.py")."""

import pathlib
import tempfile
import unittest

from patch_extension_loader import (
    CONVERTER,
    CONVERTER_PATCHES,
    EXTRACTOR_DEDUPE_UPSTREAM,
    LOADER,
    PATCHES,
    TRUST_UPSTREAM,
    apply,
    patch,
)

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

CONVERTER_UPSTREAM = """\
import com.googlecode.dex2jar.ir.ts.RemoveConstantFromSSA;
import com.googlecode.dex2jar.ir.ts.RemoveLocalFromSSA;
            private final Transformer removeLocal = new RemoveLocalFromSSA();
        try (ZipOutputStream zos = new ZipOutputStream(new FileOutputStream(tmp))) {
"""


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


class ConverterTest(unittest.TestCase):
    def test_our_step_takes_the_place_of_dex2jars(self):
        text, _ = apply(CONVERTER_UPSTREAM, CONVERTER_PATCHES)
        self.assertIn("removeLocal = new LinearRemoveLocal();", text)
        self.assertNotIn("RemoveLocalFromSSA", text)
        self.assertIn("BufferedOutputStream", text)
        self.assertEqual(apply(text, CONVERTER_PATCHES)[0], text)

    def test_another_converter_stops_the_build(self):
        with self.assertRaises(SystemExit) as raised:
            apply(CONVERTER_UPSTREAM.replace("new RemoveLocalFromSSA()", "fast"), CONVERTER_PATCHES)
        self.assertIn("copy removal step", str(raised.exception))


class PatchFileTest(unittest.TestCase):
    def write(self, root, name, text):
        path = pathlib.Path(root) / name
        path.parent.mkdir(parents=True)
        path.write_text(text, encoding="utf-8")
        return path

    def test_patches_both_files_in_a_repo(self):
        with tempfile.TemporaryDirectory() as root:
            loader = self.write(root, LOADER, UPSTREAM)
            converter = self.write(root, CONVERTER, CONVERTER_UPSTREAM)
            patch(pathlib.Path(root))
            self.assertIn("PluginAssets.resourcesFor", loader.read_text(encoding="utf-8"))
            self.assertIn("LinearRemoveLocal", converter.read_text(encoding="utf-8"))

    def test_a_missing_file_stops_the_build(self):
        with tempfile.TemporaryDirectory() as root:
            with self.assertRaises(SystemExit):
                patch(pathlib.Path(root))
            self.write(root, LOADER, UPSTREAM)
            with self.assertRaises(SystemExit) as raised:
                patch(pathlib.Path(root))
            self.assertIn("DexConverter.java", str(raised.exception))


if __name__ == "__main__":
    unittest.main()
