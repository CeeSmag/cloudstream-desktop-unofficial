"""Answers the sidecar's Cloudflare questions with "no", quickly, and remembers which sites asked.

A challenged plugin writes `request-<id>.txt` (or `fetch-<id>.txt` for the browser-only route) into
`<data>/cloudflare` and waits up to minutes for the app's verify window. The recorder has no
window, so without an answer every challenged call would hang until its timeout. The answer is a
decline in the sidecar's own format (`CloudflareExchangeFormat.kt`: `ok=false`, `reason`; the
sidecar then fails at once and remembers the decline for that site), and the step is reported as
`cloudflare`: the app can pass such sites with its verify window.
"""

import threading
from pathlib import Path

from tool_log import log_trace

DECLINE_REASON = "the extension recorder has no browser window"
POLL_SECONDS = 0.3


def decline_text() -> str:
    return f"ok=false\nreason={DECLINE_REASON}\n"


def fetch_decline_text() -> str:
    return f"ok=false\nreason={DECLINE_REASON}\ngone=true\n"


def host_of(request_text: str) -> str:
    for line in request_text.splitlines():
        if line.startswith("host="):
            return line.removeprefix("host=").strip()
    return "unknown host"


def write_atomically(path: Path, text: str) -> None:
    """The sidecar reads an answer as soon as it exists, so it must appear whole."""
    pending = path.with_suffix(".tmp")
    pending.write_text(text, encoding="utf-8")
    pending.replace(path)


class CloudflareDecliner:
    """Watches one sidecar's exchange folder; `poll_once` answers every unanswered request."""

    def __init__(self, folder: Path):
        self.folder = folder
        self._lock = threading.Lock()
        self._hosts: list[str] = []
        self._answered: set[str] = set()
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None

    def poll_once(self) -> int:
        """Answers what is waiting; returns how many requests it answered."""
        if not self.folder.is_dir():
            return 0
        answered = 0
        for prefix, answer_prefix, text in (("request-", "result-", decline_text()),
                                            ("fetch-", "fetchresult-", fetch_decline_text())):
            for request in self.folder.glob(f"{prefix}*.txt"):
                answered += self._answer(request, answer_prefix, text)
        return answered

    def _answer(self, request: Path, answer_prefix: str, text: str) -> int:
        request_id = request.stem.split("-", 1)[-1]
        try:
            host = host_of(request.read_text(encoding="utf-8"))
        except OSError:
            return 0  # the sidecar removed it between the listing and the read: nothing to answer
        with self._lock:
            if request.name in self._answered:
                return 0
            self._answered.add(request.name)
            self._hosts.append(host)
        write_atomically(self.folder / f"{answer_prefix}{request_id}.txt", text)
        log_trace(f"Declined a Cloudflare check for {host} ({request.name})")
        return 1

    def take_hosts(self) -> list[str]:
        """The sites that asked since the last call (each request once), and forgets them."""
        with self._lock:
            hosts, self._hosts = self._hosts, []
        return hosts

    def start(self) -> None:
        self._thread = threading.Thread(target=self._run, name=f"CloudflareDecliner-{self.folder.parent.name}",
                                        daemon=True)
        self._thread.start()

    def _run(self) -> None:
        while not self._stop.wait(POLL_SECONDS):
            try:
                self.poll_once()
            except OSError as error:  # a folder hiccup must not end the watch; the next poll retries
                log_trace(f"Cloudflare watch of {self.folder} failed once: {error}")

    def stop(self) -> None:
        self._stop.set()
        if self._thread:
            self._thread.join(timeout=2)
