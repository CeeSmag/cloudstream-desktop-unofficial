"""Tests of smoke_report (verdicts, the "ours" list, the files) and smoke_run's worker loop."""

import json
import tempfile
import threading
import unittest
from pathlib import Path
from queue import Queue
from unittest import mock

import smoke_report
import smoke_run
from smoke_steps import failed, record


def ok(step):
    return record(step, "ok", "fine")


def plugin(name, steps, expected=None, load=None):
    return {"name": name, "internalName": name, "version": 1, "repository": "Example Arabic", "expected": expected,
            "load": load or ok("load"), "providers": [{"name": name, "steps": steps}], "challengedHosts": []}


WORKING = [ok(step) for step in ("home", "search", "details", "links", "playable")]
MISSING_STUB = [ok("home"), ok("search"),
                failed("details", "NoSuchMethodError: android.text.Html.fromHtml(Ljava/lang/String;)", "app")]


class VerdictTest(unittest.TestCase):
    def test_verdict_every_step_ok_returns_works(self):
        self.assertEqual(smoke_report.verdict(plugin("A", WORKING)), "works")

    def test_verdict_returns_the_worst_failed_kind(self):
        steps = [failed("home", "UnknownHostException", "site"), ok("search"),
                 failed("details", "NoSuchMethodError: x", "app")]
        self.assertEqual(smoke_report.verdict(plugin("A", steps)), "app")

    def test_verdict_expected_plugin_is_never_ours(self):
        result = plugin("ExampleRegional", MISSING_STUB, expected="region-locked: one country only")
        self.assertEqual(smoke_report.verdict(result), "expected")
        self.assertEqual(smoke_report.ours([result]), [])

    def test_verdict_failed_load_counts(self):
        result = plugin("A", [], load=failed("load", "PluginSecurityDeniedException: x", "app"))
        result["providers"] = []
        self.assertEqual(smoke_report.verdict(result), "app")


class ReportTest(unittest.TestCase):
    def test_write_groups_our_failures_by_signature_and_lists_every_plugin(self):
        results = [plugin("ArabicSiteA", MISSING_STUB), plugin("Egy", MISSING_STUB), plugin("ArabicSiteB", WORKING),
                   plugin("ExampleRegional", MISSING_STUB, expected="region-locked: one country only")]
        with tempfile.TemporaryDirectory() as out:
            report = smoke_report.write(results, Path(out))
            text = report.read_text(encoding="utf-8")
            data = json.loads((Path(out) / "smoke.json").read_text(encoding="utf-8"))
        self.assertIn("4 plugins: 1 works, 2 app, 1 expected", text)
        self.assertIn("NoSuchMethodError android.text.Html.fromHtml(Ljava/lang/String;)** (2): ArabicSiteA, Egy", text)
        self.assertNotIn("ExampleRegional", text.split("## Every plugin")[0], "expected plugins are not ours")
        self.assertEqual([p["verdict"] for p in data["plugins"]], ["app", "app", "works", "expected"])
        self.assertEqual(data["counts"], {"app": 2, "works": 1, "expected": 1})

    def test_write_nothing_of_ours_says_none(self):
        with tempfile.TemporaryDirectory() as out:
            text = smoke_report.write([plugin("A", WORKING)], Path(out)).read_text(encoding="utf-8")
        self.assertIn("## Ours to fix\n\nNone.", text)


class CompareTest(unittest.TestCase):
    @staticmethod
    def saved(name, verdict):
        return {"internalName": name, "name": name, "verdict": verdict}

    def test_compare_verdicts_returns_worse_and_better(self):
        before = [self.saved("ArabicSiteA", "works"), self.saved("ArabicSiteB", "app"), self.saved("Egy", "works")]
        after = [plugin("ArabicSiteA", MISSING_STUB), plugin("ArabicSiteB", WORKING), plugin("Egy", WORKING)]
        change = smoke_report.compare(before, after)
        self.assertEqual(change["worse"], [("ArabicSiteA", "works", "app")])
        self.assertEqual(change["better"], [("ArabicSiteB", "app", "works")])

    def test_compare_milder_failure_is_better_and_new_plugin_is_not_compared(self):
        before = [self.saved("A", "app")]
        after = [plugin("A", [failed("home", "UnknownHostException", "site")]), plugin("New", MISSING_STUB)]
        change = smoke_report.compare(before, after)
        self.assertEqual(change, {"worse": [], "better": [("A", "app", "site")]})

    def test_compare_expected_plugins_are_not_compared(self):
        before = [self.saved("ExampleRegional", "works")]
        after = [plugin("ExampleRegional", MISSING_STUB, expected="region-locked: one country only")]
        self.assertEqual(smoke_report.compare(before, after), {"worse": [], "better": []})

    def test_write_with_a_before_run_puts_got_worse_first(self):
        before = [self.saved("ArabicSiteA", "works")]
        with tempfile.TemporaryDirectory() as out:
            report = smoke_report.write([plugin("ArabicSiteA", MISSING_STUB)], Path(out), before=before)
            text = report.read_text(encoding="utf-8")
        self.assertLess(text.index("## Got worse"), text.index("## Ours to fix"))
        self.assertIn("**ArabicSiteA**: works -> app", text)


class ExitCodeTest(unittest.TestCase):
    def test_exit_code_ours_or_a_regression_returns_one(self):
        self.assertEqual(smoke_report.exit_code([plugin("A", WORKING)], None), 0)
        self.assertEqual(smoke_report.exit_code([plugin("A", MISSING_STUB)], None), 1)
        regression = {"worse": [("A", "works", "site")], "better": []}
        self.assertEqual(smoke_report.exit_code([plugin("A", WORKING)], regression), 1,
                         "a plugin that got worse fails the run even when it is not ours")


class WorkerLoopTest(unittest.TestCase):
    def test_work_through_one_plugin_breaking_the_tool_is_recorded_and_the_rest_run(self):
        tasks = Queue()
        for index, name in enumerate(["Bad", "Good"]):
            tasks.put((index, {"internalName": name, "name": name, "version": 1}))
        shared = {"lock": threading.Lock(), "results": [None, None], "total": 2, "regional": []}

        def smoke(worker, listing, settings, expected):
            if listing["name"] == "Bad":
                raise ValueError("broken listing")
            return plugin("Good", WORKING)
        with mock.patch.object(smoke_run, "smoke_plugin", side_effect=smoke), \
                mock.patch.object(smoke_run, "announce"):
            smoke_run.work_through(worker=None, tasks=tasks, settings=None, shared=shared)
        bad, good = shared["results"]
        self.assertEqual(smoke_report.verdict(bad), "app")
        self.assertIn("the smoke run itself failed", bad["load"]["detail"])
        self.assertEqual(smoke_report.verdict(good), "works")


if __name__ == "__main__":
    unittest.main()
