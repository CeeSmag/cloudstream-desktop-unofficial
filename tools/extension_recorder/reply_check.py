"""Talks to the app's `plugin-reply-check` command (tools/plugin_reply_check): could the app read
this reply, and would it find these streams playable? Nothing of either is reimplemented here.

One command per sidecar worker, so a slow stream check never holds up another worker. Every
request has a timeout; a command that stops answering is restarted for the next request.
"""

import json
import subprocess
from queue import Empty, Queue
from threading import Thread

from sidecar_env import REPO_ROOT
from tool_log import log_trace

BUILD_COMMAND = ["cargo", "build", "--quiet", "-p", "plugin_reply_check", "--bin", "plugin-reply-check",
                 "--message-format=json-render-diagnostics"]

DECODE_TIMEOUT = 30.0
# Probes take up to 8 s each, twice when a host refuses ranges; three of them, plus a margin.
CHECK_TIMEOUT = 90.0


def build(run=subprocess.run) -> list[str]:
    """Builds the command once, before the workers start it, and returns how to start it. The
    executable is started directly, not through `cargo run`: stopping cargo would not stop it."""
    completed = run(BUILD_COMMAND, cwd=REPO_ROOT, capture_output=True, text=True, check=False)
    if completed.returncode != 0:
        raise RuntimeError(f"building plugin-reply-check failed: {completed.stderr.strip()}")
    for line in completed.stdout.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("reason") == "compiler-artifact" and message.get("executable"):
            return [message["executable"]]
    raise RuntimeError("cargo built plugin-reply-check but did not say where the executable is")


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
