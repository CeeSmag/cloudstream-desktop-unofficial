"""Tests of cloudflare_answer (the app's verify window for challenged plugins) and of the longer
wait it gives a sidecar call. The reader thread and the worker share the answerer's state, so it
has race tests (RULES.md section 9). `RealAnswerContractTest` runs the real cloudflare-answer
command with cloudflare_bridge's fake helper when cargo is available (no window, no network)."""

import os
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

import cargo_build
import cloudflare_answer
import sidecar_process
from cloudflare_answer import CloudflareAnswerer


def answerer(clock=time.monotonic):
    return CloudflareAnswerer(["unused"], clock=clock)


class EventTest(unittest.TestCase):
    def test_apply_solved_check_is_not_handed_out_as_unsolved(self):
        answer = answerer()
        answer.apply({"event": "asked", "host": "ak.test", "id": "r1"})
        self.assertTrue(answer.is_checking(), "the call that caused it keeps waiting")
        answer.apply({"event": "verifying", "host": "ak.test", "id": "r1"})
        answer.apply({"event": "passed", "host": "ak.test", "id": "r1"})
        self.assertFalse(answer.is_checking())
        self.assertEqual(answer.take_hosts(), [])
        self.assertEqual(answer.solved_hosts(), ["ak.test"])

    def test_apply_failed_or_dismissed_check_is_handed_out_once(self):
        answer = answerer()
        answer.apply({"event": "asked", "host": "ak.test", "id": "r1"})
        answer.apply({"event": "failed", "host": "ak.test", "id": "r1", "reason": "the window was closed"})
        answer.apply({"event": "asked", "host": "cima.test", "id": "r2"})
        answer.apply({"event": "dismissed", "id": "r2"})
        self.assertEqual(answer.take_hosts(), ["ak.test", "cima.test"], "a dismissal names its site")
        self.assertEqual(answer.take_hosts(), [])

    def test_take_hosts_waits_for_an_open_check_that_ends_within_the_grace(self):
        answer = answerer()
        answer.apply({"event": "verifying", "host": "ak.test", "id": "r1"})
        later = threading.Timer(0.1, answer.apply, args=({"event": "passed", "host": "ak.test", "id": "r1"},))
        later.start()
        self.assertEqual(answer.take_hosts(), [], "the outcome read just after the call counts")
        later.join()

    def test_take_hosts_check_still_open_after_the_grace_is_unsolved(self):
        now = [0.0]

        def clock():
            now[0] += 1.0
            return now[0]
        answer = answerer(clock)
        answer.apply({"event": "verifying", "host": "ak.test", "id": "r1"})
        self.assertEqual(answer.take_hosts(), ["ak.test"])
        self.assertFalse(answer.is_checking())


class AnswererRaceTest(unittest.TestCase):
    def test_reader_and_worker_threads_count_every_outcome_exactly_once(self):
        answer = answerer()
        checks = 400
        taken: list[str] = []
        start = threading.Barrier(3)

        def read():  # the command's reader thread
            start.wait()
            for number in range(checks):
                answer.apply({"event": "asked", "host": f"h{number}.test", "id": f"r{number}"})
                outcome = "passed" if number % 2 else "failed"
                answer.apply({"event": outcome, "host": f"h{number}.test", "id": f"r{number}"})

        def work():  # the worker, between its calls
            start.wait()
            for _ in range(checks):
                answer.is_checking()
                taken.extend(answer.take_hosts())

        threads = [threading.Thread(target=read), threading.Thread(target=work), threading.Thread(target=work)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join(timeout=20)
            self.assertFalse(thread.is_alive(), "a thread hung")
        taken.extend(answer.take_hosts())
        failed = {f"h{number}.test" for number in range(checks) if number % 2 == 0}
        passed = {f"h{number}.test" for number in range(checks) if number % 2}
        self.assertEqual(len(taken), len(set(taken)), "no site handed out twice")
        self.assertTrue(failed <= set(taken), "every failed check is handed out")
        self.assertTrue(set(answer.solved_hosts()) <= passed, "only passed checks count as solved")
        self.assertFalse(answer.is_checking())


class VerifyWindowTest(unittest.TestCase):
    def test_verify_window_explicit_helper_wins(self):
        with tempfile.NamedTemporaryFile(delete=False) as helper:
            path = helper.name
        try:
            with mock.patch.dict(os.environ, {"CS_VERIFY_HELPER": path}):
                self.assertEqual(cloudflare_answer.verify_window(run=None), path)
        finally:
            os.unlink(path)

    def test_verify_window_explicit_helper_missing_raises(self):
        with mock.patch.dict(os.environ, {"CS_VERIFY_HELPER": "/nowhere/cloudstream-verify"}):
            with self.assertRaisesRegex(RuntimeError, "not a file"):
                cloudflare_answer.verify_window(run=None)

    def test_verify_window_on_windows_without_the_loader_says_how_to_get_it(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.dict(os.environ, {"CS_VERIFY_HELPER": ""}), \
                mock.patch.object(cargo_build, "executable", return_value=str(Path(folder) / "verify.exe")), \
                mock.patch.object(sys, "platform", "win32"):
            with self.assertRaisesRegex(RuntimeError, "WebView2Loader.dll.*--cloudflare decline"):
                cloudflare_answer.verify_window(loader=lambda: None)

    def test_verify_window_on_windows_puts_the_pinned_loader_beside_it(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.dict(os.environ, {"CS_VERIFY_HELPER": ""}), \
                mock.patch.object(cargo_build, "executable", return_value=str(Path(folder) / "verify.exe")), \
                mock.patch.object(sys, "platform", "win32"):
            pinned = Path(folder) / "pinned.dll"
            pinned.write_bytes(b"MZ")
            cloudflare_answer.verify_window(loader=lambda: pinned)
            self.assertEqual((Path(folder) / "WebView2Loader.dll").read_bytes(), b"MZ")


class SlowReply:
    """A sidecar whose reply comes after `delay` seconds."""

    def __init__(self, delay):
        self.delay = delay
        self.stdin = self
        self.stdout = self
        self.pid = 1

    def write(self, text):
        pass

    def flush(self):
        pass

    def readline(self):
        time.sleep(self.delay)
        return '{"id": 1, "result": "late"}\n'

    def poll(self):
        return None


class KeepWaitingTest(unittest.TestCase):
    def sidecar(self, delay):
        with mock.patch.object(sidecar_process.SidecarProcess, "start"):
            process = sidecar_process.SidecarProcess("/home", "/jdk", Path(tempfile.gettempdir()) / "kw")
        process.proc = SlowReply(delay)
        process.restart = mock.Mock()
        return process

    def test_call_while_a_check_is_open_waits_past_its_timeout(self):
        reply, _ = self.sidecar(1.3).call("search", {}, timeout=0.2, keep_waiting=lambda: True)
        self.assertEqual(reply["result"], "late")

    def test_call_without_an_open_check_times_out(self):
        process = self.sidecar(1.3)
        with self.assertRaises(TimeoutError):
            process.call("search", {}, timeout=0.2, keep_waiting=lambda: False)
        process.restart.assert_called_once()


def fake_helper_wrapper(folder: Path, fake: str) -> str:
    """cloudflare-answer starts the helper with --exchange/--profile only; the fake also needs --mode."""
    if sys.platform == "win32":
        wrapper = folder / "fake_helper.cmd"
        wrapper.write_text(f'@echo off\r\n"{fake}" --mode watch %*\r\n', encoding="utf-8")
    else:
        wrapper = folder / "fake_helper.sh"
        wrapper.write_text(f'#!/bin/sh\nexec "{fake}" --mode watch "$@"\n', encoding="utf-8")
        wrapper.chmod(wrapper.stat().st_mode | stat.S_IEXEC)
    return str(wrapper)


@unittest.skipUnless(shutil.which("cargo"), "needs cargo to build cloudflare-answer and the fake helper")
class RealAnswerContractTest(unittest.TestCase):
    def test_a_challenge_is_approved_answered_and_reported_solved(self):
        fake_build = ["cargo", "build", "--quiet", "-p", "cloudflare_bridge", "--features", "test-support",
                      "--bin", "fake_verify_helper", "--message-format=json-render-diagnostics"]
        run_fake = lambda command, **kwargs: subprocess.run(fake_build, **kwargs)
        fake = cargo_build.executable("cloudflare_bridge", "fake_verify_helper", run=run_fake)
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            exchange = folder / "cloudflare"
            answer = CloudflareAnswerer([cloudflare_answer.answer_command(), "--exchange", str(exchange),
                                         "--helper", fake_helper_wrapper(folder, fake), "--profile",
                                         str(folder / "profile")])
            answer.start()
            try:
                deadline = time.monotonic() + 10
                while not exchange.is_dir() and time.monotonic() < deadline:
                    time.sleep(0.05)
                (exchange / "request-r1.tmp").write_text("id=r1\nhost=ak.test\nurl=https://ak.test/x\nmethod=GET\n")
                (exchange / "request-r1.tmp").replace(exchange / "request-r1.txt")
                result = exchange / "result-r1.txt"
                while not result.is_file() and time.monotonic() < deadline + 10:
                    time.sleep(0.05)
                self.assertIn("ok=true", result.read_text(encoding="utf-8"), "the sidecar gets the pass")
                self.assertEqual(answer.take_hosts(), [])
                self.assertEqual(answer.solved_hosts(), ["ak.test"])
            finally:
                answer.stop()


if __name__ == "__main__":
    unittest.main()
