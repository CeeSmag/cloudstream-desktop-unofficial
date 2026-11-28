"""Opens the app's Cloudflare window for a challenged plugin, for the person running the check.

A challenged plugin writes `request-<id>.txt` into its sidecar's `<data>/cloudflare` and waits (up
to 4 minutes) for the app. `CloudflareAnswerer` runs `tools/cloudflare_answer`: the app's own
watcher (`cloudflare_bridge`) on that folder, which starts the app's `cloudstream-verify` window
for each site that asks (the person who started the run is the viewer, so "Verify" is pressed for
them). Solved sites are kept as saved passes in one folder for every worker, so a site is solved
once per run of passes, as in the app.

While a check is open, the sidecar call that caused it is still waiting; `is_checking` lets that
call wait longer instead of timing out (as the app extends a call's deadline).

The same interface as `CloudflareDecliner` (`start`, `stop`, `take_hosts`): `take_hosts` returns
the sites that challenged and were *not* solved, so a solved challenge never blames a step.
"""

import json
import os
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

import cargo_build
from sidecar_env import REPO_ROOT
from tool_log import log_info, log_trace, log_warn

# A step's last call may return just before its check's outcome is read; take_hosts waits this
# long for open checks to end before it calls them unsolved.
OUTCOME_GRACE_SECONDS = 2.0
VERIFY_VARIABLE = "CS_VERIFY_HELPER"
LOADER_CACHE = REPO_ROOT / "target" / "bundle-cache" / "webview2loader-x64"


def webview2_loader(cache: Path = LOADER_CACHE) -> Path | None:
    """The pinned WebView2Loader.dll scripts/build_release.ps1 downloaded and checked, newest first."""
    found = sorted(cache.glob("*/WebView2Loader.dll"))
    return found[-1] if found else None


def verify_window(run=subprocess.run, loader=webview2_loader) -> str:
    """The app's verify window: `CS_VERIFY_HELPER`, else built from this checkout (on Windows with
    the pinned WebView2Loader.dll beside it, which the window loads at run time)."""
    explicit = os.environ.get(VERIFY_VARIABLE, "")
    if explicit:
        if not Path(explicit).is_file():
            raise RuntimeError(f"{VERIFY_VARIABLE}={explicit} is not a file")
        return explicit
    window = Path(cargo_build.executable("cloudflare_window", "cloudstream-verify", run))
    if sys.platform == "win32" and not (window.parent / "WebView2Loader.dll").is_file():
        dll = loader()
        if dll is None:
            raise RuntimeError("the verify window needs WebView2Loader.dll: run scripts\\build_release.ps1 once "
                               f"(it downloads the pinned one into {LOADER_CACHE}), set {VERIFY_VARIABLE}, "
                               "or pass --cloudflare decline")
        shutil.copyfile(dll, window.parent / "WebView2Loader.dll")
    return str(window)


def answer_command(run=subprocess.run) -> str:
    return cargo_build.executable("cloudflare_answer", "cloudflare-answer", run)


class CloudflareAnswerer:
    def __init__(self, command: list[str], popen=subprocess.Popen, clock=time.monotonic):
        self.command = command
        self.popen = popen
        self.clock = clock
        self.proc = None
        self._changed = threading.Condition()
        self._open: dict[str, str] = {}  # request id -> host, while its check runs
        self._unsolved: list[str] = []
        self._solved: set[str] = set()

    def apply(self, event: dict) -> None:
        """One line of the command, applied to what is open, solved and unsolved."""
        kind, request, host = event.get("event"), event.get("id", ""), event.get("host", "")
        with self._changed:
            if kind in ("asked", "verifying"):
                self._open[request] = host
                if kind == "asked":
                    log_info(f"Cloudflare check for {host}: solve it in the window that opened")
            elif kind == "passed":
                self._open.pop(request, None)
                self._solved.add(host)
            elif kind in ("failed", "dismissed"):
                host = self._open.pop(request, None) or host
                self._unsolved.append(host or "unknown host")
                log_warn(f"Cloudflare check for {host or request} not solved: {event.get('reason', kind)}")
            self._changed.notify_all()

    def is_checking(self) -> bool:
        with self._changed:
            return bool(self._open)

    def take_hosts(self) -> list[str]:
        """The sites that challenged and were not solved since the last call; waits briefly for
        checks that are still open, so their outcome counts."""
        deadline = self.clock() + OUTCOME_GRACE_SECONDS
        with self._changed:
            while self._open and self.clock() < deadline:
                self._changed.wait(timeout=0.05)
            unsolved, self._unsolved = self._unsolved + list(self._open.values()), []
            self._open.clear()
        return unsolved

    def solved_hosts(self) -> list[str]:
        with self._changed:
            return sorted(self._solved)

    def start(self) -> None:
        self.proc = self.popen(self.command, cwd=REPO_ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, text=True, encoding="utf-8", bufsize=1)
        threading.Thread(target=self._read, args=(self.proc,), daemon=True, name="CloudflareAnswerer").start()

    def _read(self, proc) -> None:
        for line in proc.stdout:
            try:
                self.apply(json.loads(line))
            except json.JSONDecodeError:
                log_trace(f"cloudflare-answer printed something that is not an event: {line.strip()}")

    def stop(self) -> None:
        """Closing stdin ends the command, which closes the window."""
        if self.proc is not None:
            try:
                self.proc.stdin.close()
                self.proc.wait(timeout=10)
            except (OSError, subprocess.TimeoutExpired):
                self.proc.kill()
            self.proc = None
