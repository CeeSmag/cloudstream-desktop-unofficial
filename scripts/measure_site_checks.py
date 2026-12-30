"""Measures what site checks cost: processor time, memory and waiting time (Windows).

Starts `cloudstream-verify` on a stand-in app window, as check_verify_card.py does, with local pages
that look like Cloudflare's: a ring that turns, and a script that asks every quarter of a second
whether it may go on. Nothing leaves the PC. Processor time and memory are those of the helper and
of every browser process under it; 100 % is one busy core.

    python scripts/measure_site_checks.py <cloudstream-verify> [--runs 3] [--json out.json]
        [--only first,card] [--page ring|frames] [--gpu] [--detailed] [--unseen 2]

* first: one check in a helper that has to start, then a second one in the running helper; neither
  needs the viewer;
* unseen: 1 and 2 checks that run out of the viewer's sight, and 2 with 2 more that wait for their turn
  (--unseen 4 measures up to 4 at once, with a helper built for that many: `MAX_UNSEEN`);
* card: one check on the card, and with 3 more sites that need the viewer as well; how the card
  follows the app's window, and the same with the app minimised and the card closed;
* after: what the site itself costs once its check is passed (its page is full of pictures and
  scripts), and what is left once the helper is quiet;
* app (with --app): the whole app at rest, the time for its checks, and with a card on screen.
"""

import argparse
import ctypes
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from ctypes import wintypes
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Event, Thread

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_verify_window import HOST, Helper, Page  # noqa: E402

MIB = 1024 * 1024
WATCH_SECS = 5
MAX_UNSEEN = 2  # as in crates/cloudflare_window/src/check_course.rs
QUIET_AFTER_SECS = 26  # a passed window nobody used is let go after 20 s
RING = """<div style="width:64px;height:64px;border:8px solid #888;border-top-color:#111;border-radius:50%;
animation:turn 1s linear infinite"></div><style>@keyframes turn{to{transform:rotate(1turn)}}</style>"""
# What a site full of pictures, scripts and advertisements does once its check is passed.
BUSY_SITE = """<title>The site</title><script>
const kept = []; let sum = 0;
for (let round = 0; round < 60; round++) kept.push(new Array(130000).fill(round).map((n, i) => ({n, i})));
setInterval(() => { const end = performance.now() + 60; while (performance.now() < end) sum += Math.sqrt(sum + 1); }, 200);
for (let n = 0; n < 30; n++) { const picture = new Image(); picture.src = '/picture/' + n; document.append(picture); }
</script>"""
COUNT = "(function count(){ requestAnimationFrame(count); })();"


class CheckPage(Page):
    """A challenge that passes when the server says so."""

    def do_GET(self):
        kind, _, name = self.path.strip("/").partition("/")
        if kind == "told":
            return self.html(self.server.word[name])
        if name.endswith("?solved=1"):
            name = name.partition("?")[0]
            body = BUSY_SITE if name == "busy" else "<title>The site</title>"
            return super().html(body, headers=[("Set-Cookie", f"cf_clearance={name}; Path=/; HttpOnly")])
        if kind == "picture":
            return self.reply("x" * 400_000, "image/png")
        return super().do_GET()

    def html(self, body, status=200, headers=None):
        if status == 403:
            name = self.path.rsplit("/", 1)[-1]
            count = COUNT if self.server.page == "frames" else ""
            body = f"""<h1>One moment</h1>{RING}<div><input type="hidden" name="cf-turnstile-response"></div>
            <script>{count} setInterval(async () => {{
                if (await (await fetch('/told/{name}')).text() === 'pass') location.search = '?solved=1';
            }}, 250);</script>"""
        super().html(body, status, headers)


# --- what the helper and its browser use ----------------------------------------------------------


class ProcessEntry(ctypes.Structure):
    _fields_ = [
        ("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("pid", wintypes.DWORD),
        ("heap", ctypes.c_size_t), ("module", wintypes.DWORD), ("threads", wintypes.DWORD),
        ("parent", wintypes.DWORD), ("priority", wintypes.LONG), ("flags", wintypes.DWORD),
        ("name", ctypes.c_wchar * 260),
    ]


class MemoryCounters(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
        (name, ctypes.c_size_t)
        for name in ("peak_set", "set", "peak_paged", "paged", "peak_other", "other", "pagefile",
                     "peak_pagefile", "private", "private_set", "shared_commit")
    ]


KERNEL = ctypes.WinDLL("kernel32") if os.name == "nt" else None
if KERNEL:
    KERNEL.OpenProcess.restype = wintypes.HANDLE
    KERNEL.CreateToolhelp32Snapshot.restype = wintypes.HANDLE


def all_processes():
    """Every process with its parent."""
    snapshot = wintypes.HANDLE(KERNEL.CreateToolhelp32Snapshot(2, 0))
    entry = ProcessEntry(size=ctypes.sizeof(ProcessEntry))
    found = []
    more = KERNEL.Process32FirstW(snapshot, ctypes.byref(entry))
    while more:
        found.append((entry.pid, entry.parent))
        more = KERNEL.Process32NextW(snapshot, ctypes.byref(entry))
    KERNEL.CloseHandle(snapshot)
    return found


def tree_of(root, processes):
    """`root` and every process under it."""
    children = defaultdict(list)
    for pid, parent in processes:
        children[parent].append(pid)
    found, todo = set(), [root]
    while todo:
        pid = todo.pop()
        if pid not in found:
            found.add(pid)
            todo.extend(children[pid])
    return found


def cycles(handle):
    """Processor cycles used so far. The usual CPU times miss work shorter than a clock tick."""
    value = ctypes.c_uint64()
    KERNEL.QueryProcessCycleTime(handle, ctypes.byref(value))
    return value.value


def cycles_per_second():
    me = wintypes.HANDLE(KERNEL.OpenProcess(0x1000, False, os.getpid()))
    start, begun = time.perf_counter(), cycles(me)
    while time.perf_counter() - start < 0.5:
        pass
    return (cycles(me) - begun) / (time.perf_counter() - start)


class Tree:
    """Follows the helper and its browser. A process that ended still counts with what it used."""

    def __init__(self, pid):
        self.root = pid
        self.handles = {}
        self.peak = (0, 0, 0)
        self.stop = Event()
        self.thread = Thread(target=self.follow, daemon=True)
        self.thread.start()

    def follow(self):
        while not self.stop.wait(0.05):
            self.look()

    def look(self):
        for pid in tree_of(self.root, all_processes()) - self.handles.keys():
            handle = KERNEL.OpenProcess(0x00100000 | 0x1000 | 0x0010, False, pid)
            if handle:
                self.handles[pid] = wintypes.HANDLE(handle)
        now = self.memory()
        self.peak = tuple(max(one, other) for one, other in zip(self.peak, now))

    def memory(self):
        """Private working set and commit in MiB, and how many processes run."""
        working, commit, count = 0, 0, 0
        for handle in list(self.handles.values()):
            if KERNEL.WaitForSingleObject(handle, 0) == 0:
                continue  # it ended
            counters = MemoryCounters(size=ctypes.sizeof(MemoryCounters))
            KERNEL.K32GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.size)
            working, commit, count = working + counters.private_set, commit + counters.private, count + 1
        return round(working / MIB, 1), round(commit / MIB, 1), count

    def cycles(self):
        return sum(cycles(handle) for handle in list(self.handles.values()))

    def close(self):
        self.stop.set()
        self.thread.join()
        for handle in self.handles.values():
            KERNEL.CloseHandle(handle)


# --- the checks -----------------------------------------------------------------------------------


class Session:
    """A helper on the stand-in window, with the times its words arrived."""

    def __init__(self, options, app, server, folder):
        from check_verify_card import place

        self.app, self.server, self.folder, self.place = app, server, folder, place
        self.per_second, self.unseen = options.per_second, options.unseen
        environment = {**os.environ, **({"CS_VERIFY_GPU": "on"} if options.gpu else {})}
        command = [
            options.helper.resolve(), "--exchange", folder, "--profile", folder / "profile",
            "--resolve-profiles", folder / "resolve_profiles", *(["--debug"] if options.detailed else []),
        ]
        self.began = time.perf_counter()
        self.proc = subprocess.Popen(
            command, cwd=folder, env=environment, creationflags=subprocess.CREATE_NO_WINDOW, text=True,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8",
        )
        self.tree = Tree(self.proc.pid)
        app.helper_pid = self.proc.pid
        self.heard = {}
        self.helper = Helper.__new__(Helper)
        self.helper.proc, self.helper.server, self.helper.folder = self.proc, server, folder
        Thread(target=self.listen, daemon=True).start()

    def listen(self):
        for line in self.proc.stdout:
            fields = line.rstrip().split("\t")
            if len(fields) >= 3:
                self.heard.setdefault((fields[0], fields[2]), time.perf_counter())

    def ask(self, name, word=""):
        """Starts the check of a site of its own; `word` is what its page is told."""
        self.server.word[name] = word
        host = f"{name}.localhost"
        url = f"http://{host}:{self.server.server_port}/challenge/{name}"
        self.helper.send("verify", name, host, url, "GET", "0")
        return time.perf_counter()

    def when(self, word, name, seconds=30):
        self.app.until(f"{word} for {name}", lambda: (word, name) in self.heard, seconds)
        return self.heard[(word, name)]

    def use(self, seconds=WATCH_SECS):
        """Percent of one core over the next `seconds`."""
        start, begun = time.perf_counter(), self.tree.cycles()
        self.app.pump(seconds)
        return 100 * (self.tree.cycles() - begun) / self.per_second / (time.perf_counter() - start)

    def used(self):
        """Processor seconds since the helper started."""
        return self.tree.cycles() / self.per_second

    def close(self):
        self.proc.stdin.close()
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        self.tree.close()


def ms(seconds):
    return round(seconds * 1000)


def measure_first(session):
    session.place(session.helper, session.app)
    session.ask("cold", "pass")
    page, passed = session.when("checking", "cold"), session.when("passed", "cold")
    figures = {
        "first: page after ms": ms(page - session.began),
        "first: passed after ms": ms(passed - session.began),
        "first: processor s": session.used(),
        "first: peak memory MiB": session.tree.peak[0],
        "first: peak commit MiB": session.tree.peak[1],
    }
    session.app.pump(1)
    before = session.used()
    asked = session.ask("warm", "pass")
    page, passed = session.when("checking", "warm"), session.when("passed", "warm")
    session.app.pump(0.5)
    return {
        **figures,
        "next: page after ms": ms(page - asked),
        "next: passed after ms": ms(passed - asked),
        "next: processor s": session.used() - before,
    }


def measure_unseen(session):
    """The pages have to stay out of sight while they are watched, so this has to be done within `PAGE_TIME`."""
    session.place(session.helper, session.app)
    session.ask("starts", "pass")
    session.when("passed", "starts")
    figures = {}
    counts = [(count, 0) for count in range(1, session.unseen + 1)] + [(session.unseen, 2)]
    for running, waiting in counts:
        names = [f"n{running}-{waiting}-{number}" for number in range(running + waiting)]
        for name in names:
            session.ask(name)
        begun = lambda: [name for name in names if ("checking", name) in session.heard]  # noqa: E731
        session.app.until(f"{running} pages", lambda: len(begun()) == running)
        session.app.pump(1)
        what = f"{running} unseen" + (f", {waiting} waiting" if waiting else "")
        figures[f"{what}: processor %"] = session.use(4)
        figures[f"{what}: memory MiB"], figures[f"{what}: commit MiB"] = session.tree.memory()[:2]
        called = [name for name in names if ("needs-input", name) in session.heard]
        if len(begun()) != running or called:
            raise AssertionError(f"{what}: {begun()} ran, {called} need the viewer")
        for name in names:
            session.helper.send("cancel", name)
        session.app.pump(1.5)
    return figures


def drag(app):
    """How far the card is behind on average while the app's window is moved by 1000 pixels a second."""
    from check_verify_card import USER32, area_of
    from check_verify_window import visible_windows

    card = next(window for window in visible_windows(app.helper_pid) if area_of(window)[:2] == app.card_area()[:2])
    left, top = area_of(app.handle)[:2]
    behind, start = [], time.perf_counter()
    while (passed := time.perf_counter() - start) < 1:
        way = round(1000 * min(passed, 1 - passed))
        USER32.SetWindowPos(app.handle, None, left + way, top, 0, 0, 0x15)  # only its place
        app.tk.update()
        behind.append(abs(area_of(card)[0] - app.card_area()[0]))
        time.sleep(0.004)
    USER32.SetWindowPos(app.handle, None, left, top, 0, 0, 0x15)
    app.pump(0.2)
    return statistics.mean(behind)


def measure_card(session):
    session.place(session.helper, session.app)
    names = [f"site{number}" for number in range(4)]
    session.ask(names[0])
    session.when("shown", names[0])
    session.app.pump(1)
    figures = {"card: processor %": session.use()}
    figures["card: memory MiB"], figures["card: commit MiB"], figures["card: processes"] = session.tree.memory()
    for name in names[1:]:
        session.ask(name)
        session.when("needs-input", name)
    session.app.pump(1)
    figures["card and 3 waiting: processor %"] = session.use()
    figures["card and 3 waiting: memory MiB"], figures["card and 3 waiting: commit MiB"] = session.tree.memory()[:2]
    figures["drag: card behind by px"] = drag(session.app)
    session.app.tk.iconify()
    session.app.pump(1)
    figures["the same, app minimised: processor %"] = session.use()
    session.app.tk.deiconify()
    session.app.pump(0.5)
    # The card is closed, for a video or a dialog; all four wait.
    session.place(session.helper, session.app, visible=False)
    session.app.pump(1)
    figures["the same, card closed: processor %"] = session.use()
    session.place(session.helper, session.app)
    session.app.pump(0.5)
    leaves = time.perf_counter()
    session.server.word[names[0]] = "pass"
    session.when("passed", names[0])
    follows = session.when("shown", names[1])
    figures["card: next site after ms"] = ms(follows - leaves)
    return figures


def measure_after(session):
    session.place(session.helper, session.app)
    session.ask("busy")
    session.when("shown", "busy")
    session.server.word["busy"] = "pass"
    session.when("passed", "busy")
    before = session.used()
    session.app.pump(1)
    figures = {}
    figures["after 1 s: memory MiB"], figures["after 1 s: commit MiB"] = session.tree.memory()[:2]
    session.app.pump(5)
    figures["after 6 s: memory MiB"], figures["after 6 s: commit MiB"] = session.tree.memory()[:2]
    session.app.pump(QUIET_AFTER_SECS - 6)
    figures["after: processor s"] = session.used() - before
    figures["after: peak commit MiB"] = session.tree.peak[1]
    figures["quiet: processor %"] = session.use(8)
    figures["quiet: memory MiB"], figures["quiet: commit MiB"], figures["quiet: processes"] = session.tree.memory()
    return figures


def measure_app(options, app_window, server, folder):
    """The whole app with a check on its card. It runs in a data folder of its own, without plugins."""
    from measure_player import prepare_data, windows_of

    data = folder / "data"
    data.mkdir()
    names = ["cold", "warm", "asks"]
    environment = {
        **os.environ, "CS_DATA_DIR": str(data), "CS_SIDECAR_HOME": str(folder), "CS_VERIFY_HELPER": str(options.helper.resolve()),
    }
    allowed = " ".join(f"{name}.localhost" for name in names)
    prepare_data(options.app, environment, data, [("cloudflare_allowed_hosts", allowed)])
    app = subprocess.Popen([options.app], env=environment, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    tree = Tree(app.pid)
    exchange = data / "sidecar" / "cloudflare"
    figures = {}

    def share(handles, seconds=WATCH_SECS):
        start, begun = time.perf_counter(), sum(map(cycles, handles))
        app_window.pump(seconds)
        return 100 * (sum(map(cycles, handles)) - begun) / options.per_second / (time.perf_counter() - start)

    def ask(name, word):
        """What the sidecar does when a site answers with a check."""
        server.word[name] = word
        url = f"http://{name}.localhost:{server.server_port}/challenge/{name}"
        pending = exchange / f"request-{name}.tmp"
        pending.write_text(f"id={name}\nhost={name}.localhost\nurl={url}\nmethod=GET\n", encoding="utf-8")
        pending.rename(exchange / f"request-{name}.txt")
        return time.perf_counter()

    try:
        app_window.until("the app's window", lambda: windows_of(app.pid), 20)
        app_window.pump(4)
        only_app = [tree.handles[app.pid]]
        figures["app at rest: processor %"] = share(only_app)
        for name in names[:2]:
            asked = ask(name, "pass")
            app_window.until("the answer", (exchange / f"result-{name}.txt").is_file, 30)
            figures[f"app: {name} check answered after ms"] = ms(time.perf_counter() - asked)
            (exchange / f"request-{name}.txt").unlink()
            (exchange / f"result-{name}.txt").unlink()
            app_window.pump(1)
        ask("asks", "")
        log = data / "logs" / "cloudstream.log"
        app_window.pump(2.5)
        rest = [handle for pid, handle in tree.handles.items() if pid != app.pid]
        start, begun = time.perf_counter(), (sum(map(cycles, only_app)), sum(map(cycles, rest)))
        app_window.pump(WATCH_SECS)
        spent = options.per_second * (time.perf_counter() - start) / 100
        figures["app with the card: processor %"] = (sum(map(cycles, only_app)) - begun[0]) / spent
        figures["its helper: processor %"] = (sum(map(cycles, rest)) - begun[1]) / spent
        if options.picture:
            from measure_player import picture

            picture(windows_of(app.pid)[0], options.picture)
        server.word["asks"] = "pass"
        app_window.until("the last answer", (exchange / "result-asks.txt").is_file, 10)
        app_window.pump(0.5)
        if "site check finished" not in log.read_text(encoding="utf-8", errors="replace"):
            raise AssertionError("the app did not log its checks")
    finally:
        app.kill()
        app.wait()
        app_window.pump(1)
        tree.close()
    return figures


PARTS = {"first": measure_first, "unseen": measure_unseen, "card": measure_card, "after": measure_after}


def run(options, app):
    figures = {}
    for part in options.parts:
        with (
            ThreadingHTTPServer((HOST, 0), CheckPage) as server,
            tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder,
        ):
            server.word, server.page = defaultdict(str), options.page
            server.ready, server.exposed = defaultdict(Event), Event()
            Thread(target=server.serve_forever, daemon=True).start()
            if part == "app":
                figures.update(measure_app(options, app, server, Path(folder)))
                server.shutdown()
                continue
            session = Session(options, app, server, Path(folder))
            try:
                figures.update(PARTS[part](session))
            finally:
                session.close()
                server.shutdown()
    return figures


def summary(runs):
    """The middle, lowest and highest value of every figure."""
    return {
        name: tuple(round(pick([one[name] for one in runs]), 2) for pick in (statistics.median, min, max))
        for name in runs[0]
    }


def main():
    if os.name != "nt":
        sys.exit("This measures the check card, which only Windows has.")
    from check_verify_card import USER32, AppWindow

    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("helper", type=Path)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--only", default=",".join(PARTS), help="which parts to measure")
    parser.add_argument("--page", choices=("ring", "frames"), default="ring")
    parser.add_argument("--unseen", type=int, default=MAX_UNSEEN, help="how many checks run out of sight at once")
    parser.add_argument("--gpu", action="store_true", help="let the browser use the graphics card")
    parser.add_argument("--detailed", action="store_true", help="with the detailed log on")
    parser.add_argument("--app", type=Path, help="cloudstream.exe, to measure the whole app as well")
    parser.add_argument("--picture", help="save what the app's window shows with the card")
    parser.add_argument("--json", type=Path)
    options = parser.parse_args()
    USER32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    options.parts = [part for part in options.only.split(",") if part in PARTS]
    if options.app:
        options.parts.append("app")
    options.per_second = cycles_per_second()
    app = AppWindow()
    figures = summary([run(options, app) for _ in range(options.runs)])
    for name, (middle, low, high) in figures.items():
        print(f"{name:42} {middle:9} ({low} to {high})")
    if options.json:
        options.json.write_text(json.dumps(figures, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
