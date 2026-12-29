"""Tries out scripts/check_lab.py with made-up sites on this PC, where a scripted viewer presses the stand-in box.

    python scripts/check_lab_try.py <helpers folder> [scenario ...] [--unseen] [--pictures <folder>] [--facts <out.json>]

With --unseen all windows open on a desktop of their own, where they disturb nobody (about 6 minutes for all). It takes no addresses: the only sites it knows are those of check_lab_pages.py, and the press goes to the place such
a page has told its server. The window under test is the one the owner uses; only the look at the mouse is replaced,
because the press is handed to the browser's window and the mouse of whoever uses this PC stays where it is.
"""

import argparse
import ctypes
import json
import msvcrt
import os
import subprocess
import sys
import tempfile
import time
from collections import Counter
from ctypes import wintypes
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_lab  # noqa: E402
from check_lab_pages import SECRET, StandInServer  # noqa: E402
from check_lab_plan import VERSIONS, read_sites  # noqa: E402
from check_verify_card import USER32, area_of, on_screen  # noqa: E402


class Pressed:
    """Tells the window of the presses made here."""

    def __init__(self):
        self.waiting = 0

    def pressed(self, _helper):
        self.waiting, was = 0, self.waiting
        return was > 0


class Viewer:
    """Uses the window as a person would: Start, a press on each box that is on the card, Close."""

    def __init__(self, args, name, sites, used_browser=None):
        self.args, self.scenario, self.server = args, name, args.server
        self.folder = Path(args.temporary) / name
        self.folder.mkdir()
        for known in list(self.server.requests):
            self.server.forget(known)
        listed = self.folder / "sites.txt"
        lines = [f"http://{site}.localhost:{self.server.server_port}/?token={SECRET}-ADDRESS" for site in sites]
        listed.write_text("# made up\n" + "\n".join(lines) + "\n", encoding="utf-8")
        self.mouse = Pressed()
        args.kept.append(self)  # Tk must not be taken down by another thread
        self.lab = check_lab.Lab(args.helpers, read_sites(listed.read_text(encoding="utf-8")), self.folder / "results",
                                 used_browser or self.folder / "no-browser", self.mouse)
        self.run, self.answered, self.seen, self.pids, self.is_over = None, 0, (0, 0.0), [], False
        self.lab.tk.bind("<Destroy>", lambda event: setattr(self, "is_over", self.is_over or event.widget is self.lab.tk))

    def pump(self, seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end and not self.is_over:
            self.lab.tk.update()
            if not self.is_over:
                self.look()
            time.sleep(0.005)

    def until(self, what, holds, seconds):
        end = time.monotonic() + seconds
        while not holds():
            assert time.monotonic() < end, f"{self.scenario}: not within {seconds} s: {what}"
            self.pump(0.03)

    def look(self):
        run = self.lab.run
        if run is not self.run:
            self.keep_facts()
            self.run, self.answered, self.seen = run, 0, (0, 0.0)
            if run:
                self.pids.append(run.proc.pid)
                self.server.forget(run.site.partition(".")[0])
        if run and self.lab.result is None and run.course.is_shown:
            self.press_box(run)

    def press_box(self, run):
        name = run.site.partition(".")[0]
        boxes = self.server.words(name, "box")
        page, box = boxes[-1] if boxes else (0, None)
        if page <= self.answered or page != len(self.server.requests[name]) or box["visibility"] != "visible":
            return
        if self.seen[0] != page:
            self.seen = (page, time.monotonic())
        if time.monotonic() - self.seen[1] < 0.5 or len(cards := on_screen(run.helper)) != 1:
            return
        browser = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def find(window, _):
            kind = ctypes.create_unicode_buffer(64)
            USER32.GetClassNameW(window, kind, len(kind))
            if kind.value == "Chrome_RenderWidgetHostHWND":
                browser.append(window)
            return True

        USER32.EnumChildWindows(next(iter(cards)), find, 0)
        left, top = (round(side) for side in self.server.words(name, "box")[-1][1]["spot"])
        self.picture("box")
        corner = area_of(next(iter(cards)))
        self.args.found.append(check_lab.MouseWatch.window_at(wintypes.POINT(corner[0] + left, corner[1] + top)) in cards)
        for message, buttons in ((0x0200, 0), (0x0201, 1), (0x0202, 0)):  # move, down, up
            USER32.PostMessageW(browser[0], message, buttons, top << 16 | left)
        self.answered = page
        self.mouse.waiting += 1

    def keep_facts(self):
        if self.run:
            name = self.run.site.partition(".")[0]
            with self.server.lock:
                self.args.facts.append({"scenario": self.scenario, "site": name, "version": self.run.version.key,
                                        "requests": list(self.server.requests[name]), "told": list(self.server.told[name])})

    def picture(self, name):
        """What the window and the card on it show. Only they are drawn, whatever else is on the screen."""
        target = self.args.pictures and self.args.pictures / f"{self.scenario}-{name}.png"
        if not target or target.exists():
            return
        from measure_player import picture
        from PIL import Image

        self.lab.tk.update()
        owner = USER32.GetAncestor(self.lab.tk.winfo_id(), 2)
        picture(owner, target)
        corner = wintypes.POINT(0, 0)
        USER32.ClientToScreen(owner, ctypes.byref(corner))
        for card in on_screen(self.lab.run.helper) if self.lab.run else ():
            part = target.with_suffix(".card.png")
            picture(card, part)
            left, top = area_of(card)[:2]
            with Image.open(target) as whole, Image.open(part) as page:
                whole.paste(page, (left - corner.x, top - corner.y))
                whole.save(target)
            part.unlink()

    def start(self):
        self.pump(0.4)
        self.picture("start")
        assert not self.pids and not any(self.server.requests.values()), "Something was sent before Start"
        self.lab.start_button.invoke()

    def to_the_end(self, seconds=240):
        self.until("the results", lambda: self.lab.folder, seconds)
        self.pump(0.3)
        self.picture("end")
        folder, root = self.lab.folder, self.lab.root
        verdict = self.lab.verdict()
        self.lab.close()
        assert self.is_over, "The window did not close"
        self.check_traces(root, folder)
        return folder, verdict

    def check_traces(self, root, folder):
        """No helper and no browser data is left, and nothing secret is in the results."""
        end = time.monotonic() + 40
        while root.exists() and time.monotonic() < end:
            time.sleep(0.2)
        assert not root.exists(), f"{root} is still there"
        assert not [pid for pid in self.pids if is_running(pid)], "A helper still runs"
        for file in folder.rglob("*") if folder else ():
            if file.is_file():
                text = file.read_text(encoding="utf-8")
                assert SECRET not in text and "127.0.0.1" not in text, f"Something secret is in {file}"


class StartupInfo(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("reserved", wintypes.LPWSTR), ("desktop", wintypes.LPWSTR), ("title", wintypes.LPWSTR)] + [
        (name, wintypes.DWORD) for name in ("x", "y", "width", "height", "columns", "rows", "fill", "flags")
    ] + [("show", wintypes.WORD), ("more", wintypes.WORD), ("extra", ctypes.c_void_p)] + [
        (name, wintypes.HANDLE) for name in ("input", "output", "error")]


class ProcessInfo(ctypes.Structure):
    _fields_ = [("process", wintypes.HANDLE), ("thread", wintypes.HANDLE), ("pid", wintypes.DWORD), ("thread_id", wintypes.DWORD)]


def run_unseen(arguments):
    """Runs this script once more on a desktop of its own; its exit code."""
    user, kernel = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
    user.CreateDesktopW.restype = wintypes.HANDLE
    kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    kernel.GetExitCodeProcess.argtypes = [wintypes.HANDLE, ctypes.c_void_p]
    desktop, all_rights, no_window, forever = f"check-lab-{os.getpid()}", 0x10000000, 0x08000000, 0xFFFFFFFF
    if not user.CreateDesktopW(desktop, None, None, 0, all_rights, None):
        sys.exit("Windows gave no desktop of its own")
    output = msvcrt.get_osfhandle(sys.stdout.fileno())
    os.set_handle_inheritable(output, True)
    use_handles = 0x100
    start = StartupInfo(size=ctypes.sizeof(StartupInfo), desktop=desktop, flags=use_handles, output=output, error=output)
    made, code = ProcessInfo(), wintypes.DWORD(1)
    line = ctypes.create_unicode_buffer(subprocess.list2cmdline([sys.executable, "-u", str(Path(__file__).resolve()), *arguments]))
    if kernel.CreateProcessW(None, line, None, None, True, no_window, None, None, ctypes.byref(start), ctypes.byref(made)):
        kernel.WaitForSingleObject(made.process, forever)
        kernel.GetExitCodeProcess(made.process, ctypes.byref(code))
    return code.value


def is_running(pid):
    listed = subprocess.run(["tasklist", "/fi", f"pid eq {pid}", "/nh", "/fo", "csv"], capture_output=True, text=True, check=False,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    return check_lab.PROGRAM in listed.stdout


def said(folder):
    """The results as the files have them: what each site and version came to, and the answer."""
    facts = json.loads((folder / "results.json").read_text(encoding="utf-8"))
    return [(run["site"].partition(".")[0], run["version"], run["outcome"]) for run in facts["runs"]], facts


def whole(args, name, sites, words, used_browser=None):
    """A test from Start to Close whose answer has to hold `words`."""
    viewer = Viewer(args, name, sites, used_browser)
    began = time.monotonic()
    viewer.start()
    folder, verdict = viewer.to_the_end()
    runs, facts = said(folder)
    print(f"\n== {name}: {len(runs)} runs in {time.monotonic() - began:.0f} s\n{(folder / 'results.txt').read_text(encoding='utf-8')}")
    assert words in verdict.sentence, verdict
    return runs, facts


def script(args):
    runs, _ = whole(args, "script", ["itself-1", "minds-script-1", "minds-script-2", "open-1"], "our script")
    outcomes = {(site, version): outcome for site, version, outcome in runs[:8]}
    assert outcomes["itself-1", "before"] == outcomes["itself-1", "now"] == "by itself", outcomes
    assert outcomes["open-1", "before"] == outcomes["open-1", "now"] == "no check", outcomes
    assert outcomes["minds-script-1", "before"] == "after a tick" and outcomes["minds-script-1", "now"] == "refused", outcomes


def place(args):
    whole(args, "place", ["minds-place-1", "minds-place-2"], "starts out of sight")


def together(args):
    whole(args, "together", ["minds-script-place-1", "minds-script-place-2"], "without all of them")


def late(args):
    whole(args, "late", ["minds-birth-1"], "starts only once it is shown")


def refused(args):
    whole(args, "refused", ["refuses-1", "refuses-2"], "old program is refused as well")


def same(args):
    """Both get in; there is no browser data of the app's here."""
    _, facts = whole(args, "same", ["ticks-1", "itself-1"], "is not the cause")
    assert any("own browser data" in note for note in facts["notes"]), facts["notes"]


def used(args):
    """A made-up browser that was at one site before. The site knows it again and refuses it."""
    profile = Path(args.temporary) / "made-up-browser"
    run = check_lab.Run(1, "knows-1.localhost", f"http://knows-1.localhost:{args.server.server_port}/", VERSIONS["now"], args.helpers,
                        Path(args.temporary) / "made-up-run", (0, 0, 0, 1, 1), Pressed())
    # Only to have a browser with a cookie: the site is asked for by hand and answers with one.
    args.server.gives.add("knows-1")
    end = time.monotonic() + 20
    while run.step() is None:
        assert time.monotonic() < end, "The made-up browser was not made"
        time.sleep(0.02)
    time.sleep(2)  # the browser writes its cookies down a moment later
    run.end()
    while not run.has_ended():
        time.sleep(0.05)
    time.sleep(1)
    (Path(args.temporary) / "made-up-run" / "browser").rename(profile)
    args.server.gives.clear()
    args.server.forget("knows-1")
    before = {file: file.stat().st_mtime_ns for file in profile.rglob("*") if file.is_file()}
    runs, _ = whole(args, "used", ["knows-1", "ticks-1"], "what it kept from before is the cause", profile)
    assert ("knows-1", "used", "refused") in runs, runs
    assert before == {file: file.stat().st_mtime_ns for file in profile.rglob("*") if file.is_file()}, "The original was changed"


def odd(args):
    """Sites that do other things, and the Skip button."""
    viewer = Viewer(args, "odd", ["blocked-1", "moved-1", "nobox-1", "gone-1"])
    viewer.start()
    for _ in range(2):  # nobody waits for the second box that never comes
        viewer.until("the site without a box", lambda: viewer.lab.run and viewer.lab.run.site.startswith("nobox")
                     and viewer.lab.run.course.is_shown and viewer.run is viewer.lab.run, 60)
        run = viewer.lab.run
        if len(viewer.lab.plan.results) > 3:
            viewer.lab.skip_button.invoke()
        viewer.until("the next one", lambda run=run: viewer.lab.run is not run, 60)
    folder, _ = viewer.to_the_end()
    runs, _ = said(folder)
    print(f"\n== odd\n{(folder / 'results.txt').read_text(encoding='utf-8')}")
    assert Counter(outcome for _, _, outcome in runs)["skipped"] == 1, runs


def stopped(args):
    viewer = Viewer(args, "stopped", ["ticks-1", "nobox-1", "ticks-2"])
    viewer.start()
    viewer.until("the second site's card", lambda: viewer.lab.run and viewer.lab.run.number == 2 and viewer.lab.run.course.is_shown, 40)
    began = time.monotonic()
    viewer.picture("before-stop")
    viewer.lab.stop_button.invoke()
    folder, verdict = viewer.to_the_end(5)
    runs, _ = said(folder)
    print(f"\n== stopped after {time.monotonic() - began:.1f} s: {runs}\n{verdict}")
    assert "stopped" in verdict.sentence and len(runs) == 1, (verdict, runs)


def closed(args):
    viewer = Viewer(args, "closed", ["ticks-1", "ticks-2"])
    viewer.start()
    viewer.until("the second site's card", lambda: viewer.lab.run and viewer.lab.run.number == 2 and viewer.lab.run.course.is_shown, 40)
    root = viewer.lab.root
    viewer.lab.tk.event_generate("<<close>>")
    USER32.PostMessageW(USER32.GetAncestor(viewer.lab.tk.winfo_id(), 2), 0x0010, 0, 0)  # WM_CLOSE, as the X in the corner
    began = time.monotonic()
    viewer.until("the window's end", lambda: viewer.is_over, 6)
    print(f"\n== closed within {time.monotonic() - began:.1f} s")
    viewer.check_traces(root, viewer.lab.folder)


SCENARIOS = {act.__name__: act for act in (script, place, together, late, refused, same, used, odd, stopped, closed)}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("helpers", type=Path)
    parser.add_argument("scenarios", nargs="*", choices=[*SCENARIOS, []])
    parser.add_argument("--unseen", action="store_true")
    parser.add_argument("--pictures", type=Path)
    parser.add_argument("--facts", type=Path, dest="facts_file")
    args = parser.parse_args()
    if args.unseen:
        sys.exit(run_unseen([word for word in sys.argv[1:] if word != "--unseen"]))
    args.helpers, args.server = args.helpers.resolve(), StandInServer()
    args.facts, args.kept, args.found = [], [], []
    if args.pictures:
        args.pictures.mkdir(parents=True, exist_ok=True)
    left, top = USER32.GetSystemMetrics(76), USER32.GetSystemMetrics(77)
    USER32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    args.server.screens = (left, top, left + USER32.GetSystemMetrics(78), top + USER32.GetSystemMetrics(79))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as args.temporary:
        for name in args.scenarios or SCENARIOS:
            SCENARIOS[name](args)
            if args.facts_file:
                args.facts_file.write_text(json.dumps(args.facts, indent=1), encoding="utf-8")
    args.server.shutdown()
    # A window that covers the card is in the way of a real press as well, so this only counts with --unseen.
    print(f"\nThe test window did what it should; {args.found.count(True)} of {len(args.found)} presses would be heard of as the "
          "mouse's too", flush=True)
    os._exit(0)


if __name__ == "__main__":
    main()
