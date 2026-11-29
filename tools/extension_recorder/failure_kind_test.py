"""Tests of failure_kind: whose fault a failed step is (real error texts from sidecar replies)."""

import json
import tempfile
import unittest
from pathlib import Path

import failure_kind
from failure_kind import APP, CLOUDFLARE, SITE, TIMEOUT


class ClassifyTest(unittest.TestCase):
    def test_classify_missing_stub_member_returns_app(self):
        text = "NoSuchMethodError: 'void android.webkit.WebView.evaluateJavascript(java.lang.String)'"
        self.assertEqual(failure_kind.classify(text), APP)

    def test_classify_missing_class_or_sandbox_refusal_returns_app(self):
        for text in ["NoClassDefFoundError: androidx/core/text/HtmlCompat",
                     "PluginSecurityDeniedException: Disallowed class 'java.lang.ProcessBuilder'",
                     "unknown method: teleport"]:
            self.assertEqual(failure_kind.classify(text), APP, text)

    def test_classify_exception_thrown_first_in_a_stub_returns_app(self):
        stderr = "java.lang.NullPointerException: view\n\tat android.webkit.WebView.loadUrl(WebView.kt:41)\n"
        self.assertEqual(failure_kind.classify("NullPointerException: view", stderr), APP)

    def test_classify_exception_thrown_in_the_plugin_returns_site(self):
        stderr = "java.lang.NullPointerException\n\tat com.arabicsitea.ArabicSiteA.load(ArabicSiteA.kt:88)\n"
        self.assertEqual(failure_kind.classify("NullPointerException: null", stderr), SITE)

    def test_classify_network_and_http_errors_returns_site(self):
        for text in ["UnknownHostException: ak.sv", "SocketTimeoutException: timeout",
                     "IOException: HTTP 403 Forbidden", "ConnectException: Failed to connect to x/1.2.3.4:443",
                     "SSLHandshakeException: PKIX path building failed"]:
            self.assertEqual(failure_kind.classify(text), SITE, text)

    def test_classify_cloudflare_decline_returns_cloudflare(self):
        text = "IOException: Cloudflare verification of ak.sv was not completed: no browser window"
        self.assertEqual(failure_kind.classify(text), CLOUDFLARE)

    def test_classify_unknown_error_returns_app(self):
        self.assertEqual(failure_kind.classify("WeirdThing: something new"), APP)

    def test_classify_timeout_without_a_reason_returns_timeout(self):
        self.assertEqual(failure_kind.classify_timeout("INFO still waiting"), TIMEOUT)
        self.assertEqual(failure_kind.classify_timeout("java.lang.NoClassDefFoundError: a/B"), APP)


class HarmlessNoticeTest(unittest.TestCase):
    NOTICE = "Exception in NiceHttp: Failed to get .source with reflection"

    def test_hint_from_stderr_harmless_notice_alone_returns_none(self):
        self.assertIsNone(failure_kind.hint_from_stderr(f"{self.NOTICE}\n{self.NOTICE}\n"))

    def test_hint_from_stderr_real_error_beside_the_notice_returns_the_error(self):
        stderr = f"{self.NOTICE}\nException in NiceHttp: java.net.SocketTimeoutException Connect timed out\n"
        self.assertIn("SocketTimeoutException", failure_kind.hint_from_stderr(stderr))

    def test_harmless_notices_each_say_why(self):
        for pattern, why in failure_kind.HARMLESS_NOTICES:
            self.assertTrue(pattern and len(why) > 20, pattern)


class SignatureTest(unittest.TestCase):
    def test_signature_same_failure_on_two_sites_returns_one_label(self):
        first = failure_kind.signature("java.lang.NoSuchMethodError: a.B.c() at https://one.test/x?t=1")
        second = failure_kind.signature("java.lang.NoSuchMethodError: a.B.c() at https://two.test/y")
        self.assertEqual(first, second)
        self.assertEqual(first, "NoSuchMethodError a.B.c() at <address>")

    def test_signature_empty_text_returns_placeholder(self):
        self.assertEqual(failure_kind.signature("  "), "no detail")


class WorstTest(unittest.TestCase):
    def test_worst_mixed_kinds_returns_the_most_severe(self):
        self.assertEqual(failure_kind.worst(["empty", "site", "app"]), APP)
        self.assertEqual(failure_kind.worst(["cloudflare", "timeout"]), TIMEOUT)
        self.assertIsNone(failure_kind.worst([]))


class ExpectedTest(unittest.TestCase):
    REPO = "https://raw.githubusercontent.com/example-owner-b/arabic-repo/refs/heads/main/repo"
    REGIONAL = [{"repository": "example-owner-b/arabic-repo", "internalName": "ExampleRegional", "reason": "one country only"}]

    def test_expected_reason_listed_plugin_returns_region_reason(self):
        listing = {"internalName": "exampleregional", "_source_repo_url": self.REPO, "status": 1}
        self.assertEqual(failure_kind.expected_reason(listing, self.REGIONAL), "region-locked: one country only")

    def test_expected_reason_same_name_in_another_repository_returns_none(self):
        listing = {"internalName": "ExampleRegional", "_source_repo_url": "https://other.test/repo.json", "status": 1}
        self.assertIsNone(failure_kind.expected_reason(listing, self.REGIONAL))

    def test_expected_reason_status_zero_returns_marked_down(self):
        listing = {"internalName": "ExampleDown", "_source_repo_url": self.REPO, "status": 0}
        self.assertIn("status 0", failure_kind.expected_reason(listing, self.REGIONAL))

    def test_load_known_regional_entry_without_reason_raises(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "known.json"
            path.write_text(json.dumps([{"repository": "r", "internalName": "A"}]), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "reason"):
                failure_kind.load_known_regional(path)

    def test_load_known_regional_example_file_is_valid(self):
        entries = failure_kind.load_known_regional(Path(__file__).resolve().parent / "known_regional.example.json")
        self.assertEqual([entry["internalName"] for entry in entries], ["ExampleRegional"])

    def test_load_known_regional_without_the_local_file_is_empty(self):
        with tempfile.TemporaryDirectory() as folder:
            self.assertEqual(failure_kind.load_known_regional(Path(folder) / "known_regional.json"), [])

if __name__ == "__main__":
    unittest.main()
