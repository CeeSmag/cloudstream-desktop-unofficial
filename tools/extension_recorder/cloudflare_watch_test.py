"""Tests of cloudflare_watch: the decline is in the sidecar's format, each request is answered once,
and the decliner's shared state holds under threads (race tests, RULES.md section 9)."""

import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

import cloudflare_watch
from cloudflare_watch import CloudflareDecliner


def ask(folder: Path, prefix: str, request_id: str, host: str) -> None:
    (folder / f"{prefix}{request_id}.txt").write_text(f"id={request_id}\nhost={host}\nurl=https://{host}/\n",
                                                     encoding="utf-8")


class DeclineTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.folder = Path(self.temp.name)
        self.decliner = CloudflareDecliner(self.folder)

    def tearDown(self):
        self.temp.cleanup()

    def test_poll_once_verification_request_writes_a_decline_the_sidecar_reads(self):
        ask(self.folder, "request-", "a1", "ak.test")
        self.assertEqual(self.decliner.poll_once(), 1)
        answer = (self.folder / "result-a1.txt").read_text(encoding="utf-8").splitlines()
        self.assertIn("ok=false", answer, "CloudflareExchangeFormat: no ok=true means declined")
        self.assertTrue(any(line.startswith("reason=") for line in answer))
        self.assertNotIn("retry=true", answer, "the sidecar remembers the decline and fails fast after it")
        self.assertEqual(self.decliner.take_hosts(), ["ak.test"])
        self.assertEqual(self.decliner.take_hosts(), [], "taken once")

    def test_poll_once_browser_fetch_request_writes_a_gone_answer(self):
        ask(self.folder, "fetch-", "b2", "cima.test")
        self.decliner.poll_once()
        self.assertIn("gone=true", (self.folder / "fetchresult-b2.txt").read_text(encoding="utf-8"))

    def test_poll_once_same_request_twice_answers_once(self):
        ask(self.folder, "request-", "c3", "ak.test")
        self.decliner.poll_once()
        self.assertEqual(self.decliner.poll_once(), 0)
        self.assertEqual(self.decliner.take_hosts(), ["ak.test"])

    def test_poll_once_missing_folder_answers_nothing(self):
        self.assertEqual(CloudflareDecliner(self.folder / "absent").poll_once(), 0)

    def test_poll_once_host_is_recorded_before_the_answer_appears(self):
        """The window that matters: the sidecar fails the step as soon as it reads the answer, and the
        step then asks which sites challenged. The host must already be there."""
        ask(self.folder, "request-", "d4", "ak.test")
        seen_when_answering = []
        real_write = cloudflare_watch.write_atomically

        def write_and_look(path, text):
            seen_when_answering.extend(self.decliner.take_hosts())
            real_write(path, text)
        with mock.patch.object(cloudflare_watch, "write_atomically", side_effect=write_and_look):
            self.decliner.poll_once()
        self.assertEqual(seen_when_answering, ["ak.test"])


class DeclinerRaceTest(unittest.TestCase):
    def test_poll_once_many_pollers_and_a_taker_answer_each_request_exactly_once(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            requests = 200
            for number in range(requests):
                ask(folder, "request-", f"r{number}", f"host{number}.test")
            decliner = CloudflareDecliner(folder)
            taken: list[str] = []
            written: list[str] = []
            written_lock = threading.Lock()
            real_write = cloudflare_watch.write_atomically

            def counting_write(path, text):
                with written_lock:
                    written.append(path.name)
                real_write(path, text)
            start = threading.Barrier(5)

            def poll():
                start.wait()
                for _ in range(8):
                    decliner.poll_once()

            def take():
                start.wait()
                for _ in range(400):
                    taken.extend(decliner.take_hosts())
            with mock.patch.object(cloudflare_watch, "write_atomically", side_effect=counting_write):
                threads = [threading.Thread(target=poll) for _ in range(4)] + [threading.Thread(target=take)]
                for thread in threads:
                    thread.start()
                for thread in threads:
                    thread.join(timeout=20)
                    self.assertFalse(thread.is_alive(), "a thread hung")
            taken.extend(decliner.take_hosts())
            self.assertEqual(len(written), requests, "each request answered exactly once")
            self.assertEqual(len(set(written)), requests)
            self.assertEqual(sorted(taken), sorted(f"host{number}.test" for number in range(requests)),
                             "each host handed out exactly once")


if __name__ == "__main__":
    unittest.main()
