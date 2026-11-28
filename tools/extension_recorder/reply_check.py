"""Talks to the app's `plugin-reply-check` command (tools/plugin_reply_check): could the app read
this reply, and would it find these streams playable? Nothing of either is reimplemented here.

One command per sidecar worker, so a slow stream check never holds up another worker. Every
request has a timeout; a command that stops answering is restarted for the next request.
"""

import json
import subprocess
from queue import Empty, Queue
from threading import Thread

import cargo_build
from sidecar_env import REPO_ROOT
from tool_log import log_trace

DECODE_TIMEOUT = 30.0
# Probes take up to 8 s each, twice when a host refuses ranges; three of them, plus a margin.
CHECK_TIMEOUT = 90.0


def build(run=subprocess.run) -> list[str]:
    """Builds the command once, before the workers start it, and returns how to start it."""
    return [cargo_build.executable("plugin_reply_check", "plugin-reply-check", run)]


class ReplyChecker:
    def __init__(self, command: list[str], popen=subprocess.Popen):
        self.command = command
        self.popen = popen
        self.proc = None
        self.answers: Queue[str] = Queue()

    def _start(self) -> None:
        self.proc = self.popen(self.command, cwd=REPO_ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, text=True, encoding="utf-8", bufsize=1)
        self.answers = Queue()
        proc, answers = self.proc, self.answers
        Thread(target=lambda: [answers.put(line) for line in proc.stdout], daemon=True,
               name="ReplyCheckReader").start()

    def ask(self, request: dict, timeout: float) -> dict:
        if self.proc is None or self.proc.poll() is not None:
            self._start()
        self.proc.stdin.write(json.dumps(request) + "\n")
        self.proc.stdin.flush()
        try:
            line = self.answers.get(timeout=timeout)
        except Empty:
            log_trace(f"plugin-reply-check gave no answer in {timeout}s; restarting it")
            self.stop()
            return {"ok": False, "reason": f"plugin-reply-check gave no answer in {timeout:.0f}s"}
        return json.loads(line)

    def decode(self, method: str, result) -> dict:
        """`{"ok": True, "summary": {...}}` or `{"ok": False, "reason": ...}`."""
        return self.ask({"decode": method, "result": result}, DECODE_TIMEOUT)

    def check(self, links: list[dict], best: int = 3) -> dict:
        """`{"ok": True, "playable": n, "checked": [{"working", "detail", ...}]}`."""
        return self.ask({"check": links, "best": best}, CHECK_TIMEOUT)

    def stop(self) -> None:
        if self.proc is not None:
            try:
                self.proc.stdin.close()
                self.proc.wait(timeout=5)
            except (OSError, subprocess.TimeoutExpired):
                self.proc.kill()
            self.proc = None
