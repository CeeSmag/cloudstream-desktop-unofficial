"""Tests of reply_check: the client of the app's plugin-reply-check command. `RealCommandContractTest`
builds and runs the real command when cargo is available (no network: decode only)."""

import json
import shutil
import subprocess
import time
import unittest

import reply_check


class FakeProcess:
    """A command that answers each request line with the scripted answer, or never (None)."""

    def __init__(self, answers):
        self.answers = list(answers)
        self.stdout = self
        self.stdin = self
        self.sent = []
        self.lines = []

    def write(self, text):
        self.sent.append(json.loads(text))
        answer = self.answers.pop(0)
        if answer is not None:
            self.lines.append(json.dumps(answer) + "\n")

    def flush(self):
        pass

    def __iter__(self):
        while self.lines or self.answers:
            if self.lines:
                yield self.lines.pop(0)
            else:
                time.sleep(0.005)  # nothing to read yet: wait like a pipe would, without spinning

    def poll(self):
        return None

    def close(self):
        pass

    def wait(self, timeout):
        return 0


class ClientTest(unittest.TestCase):
    def test_decode_sends_the_method_and_returns_the_answer(self):
        process = FakeProcess([{"ok": True, "summary": {"items": 3}}])
        checker = reply_check.ReplyChecker(["cmd"], popen=lambda *a, **k: process)
        self.assertEqual(checker.decode("search", {"items": []}), {"ok": True, "summary": {"items": 3}})
        self.assertEqual(process.sent, [{"decode": "search", "result": {"items": []}}])

    def test_ask_no_answer_in_time_returns_reason_and_restarts(self):
        started = []

        def popen(*args, **kwargs):
            started.append(FakeProcess([None, {"ok": True, "summary": {}}]))
            return started[-1]
        checker = reply_check.ReplyChecker(["cmd"], popen=popen)
        self.assertFalse(checker.ask({"decode": "load", "result": None}, timeout=0.05)["ok"])
        checker.ask({"decode": "load", "result": None}, timeout=0.05)
        self.assertEqual(len(started), 2, "a command that stopped answering is replaced")

    def test_build_returns_the_executable_cargo_names(self):
        artifact = {"reason": "compiler-artifact", "executable": "/t/debug/plugin-reply-check"}
        output = "\n".join([json.dumps({"reason": "build-script-executed"}), json.dumps(artifact)])
        run = lambda *a, **k: subprocess.CompletedProcess(a, 0, stdout=output, stderr="")
        self.assertEqual(reply_check.build(run=run), ["/t/debug/plugin-reply-check"])

    def test_build_failure_raises_with_cargo_message(self):
        run = lambda *a, **k: subprocess.CompletedProcess(a, 101, stdout="", stderr="error[E0432]")
        with self.assertRaisesRegex(RuntimeError, "plugin-reply-check failed: error.E0432"):
            reply_check.build(run=run)


@unittest.skipUnless(shutil.which("cargo"), "needs cargo to build the app's plugin-reply-check command")
class RealCommandContractTest(unittest.TestCase):
    def test_the_real_command_reads_replies_as_the_app_does(self):
        checker = reply_check.ReplyChecker(reply_check.build())
        try:
            good = checker.decode("search", {"items": [{"name": "A", "url": "u", "apiName": "P"}], "hasNext": False})
            bad = checker.decode("search", {"items": [{"name": 1}]})
            film = checker.decode("load", {"name": "F", "url": "https://s.test/f", "apiName": "P", "dataUrl": "d"})
            no_links = checker.check([], 3)
        finally:
            checker.stop()
        self.assertEqual(good, {"ok": True, "summary": {"items": 1}})
        self.assertFalse(bad["ok"])
        self.assertEqual(film["summary"]["playData"], "d")
        self.assertEqual(no_links, {"ok": True, "playable": 0, "checked": []})


if __name__ == "__main__":
    unittest.main()
