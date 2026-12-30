"""Tries out scripts/check_lab.py with made-up sites on this PC, where a scripted viewer presses the stand-in box.

    python scripts/check_lab_try.py <helpers folder> [scenario ...] [--unseen] [--pictures <folder>]

With --unseen all windows open on a desktop of their own, where they disturb nobody (about 6 minutes for all). It takes
no addresses: the only sites it knows are those of check_lab_pages.py, and the press goes to the place such a page has
told its server, handed to the browser's window. The mouse of whoever uses this PC stays where it is.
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
from check_lab_plan import read_sites  # noqa: E402
from check_verify_card import USER32, area_of, on_screen  # noqa: E402


class Viewer:
    """Uses the window as a person would: Start, a press on each box that is on the card, Close."""

    def __init__(self, args, name, sites):
        self.args, self.scenario, self.server = args, name, args.server
        self.folder = Path(args.temporary) / name
        self.folder.mkdir()
        for known in list(self.server.requests):
            self.server.forget(known)
        listed = self.folder / "sites.txt"
        lines = [f"http://{site}.localhost:{self.server.server_port}/?token={SECRET}-ADDRESS" for site in sites]
        listed.write_text("# made up\n" + "\n".join(lines) + "\n", encoding="utf-8")
        args.kept.append(self)  # Tk must not be taken down by another thread
        self.lab = check_lab.Lab(args.helpers, read_sites(listed.read_text(encoding="utf-8")), self.folder / "results")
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
            self.keep_starts()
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
        if page <= self.answered or page != self.server.requests[name] or box["visibility"] != "visible":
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
        for message, buttons in ((0x0200, 0), (0x0201, 1), (0x0202, 0)):  # move, down, up
            USER32.PostMessageW(browser[0], message, buttons, top << 16 | left)
        self.answered = page

    def keep_starts(self):
        """Where the pages of the run that is over said they were, when they began and when they were pressed."""
        if self.run:
            name, is_seen = self.run.site.partition(".")[0], self.server.is_on_screen
            starts = [said["visibility"] == "visible" and is_seen(said) for _, said in self.server.words(name, "began")]
            presses = [is_seen(said) and not said["scrolled"] for _, said in self.server.words(name, "pressed")]
            self.args.starts.append((self.scenario, name, self.run.key, starts, presses, self.server.requests[name]))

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


def whole(args, name, sites, words):
    """A test from Start to Close whose answer has to hold `words`."""
    viewer = Viewer(args, name, sites)
    began = time.monotonic()
    viewer.start()
    folder, verdict = viewer.to_the_end()
    runs, _ = said(folder)
    print(f"\n== {name}: {len(runs)} runs in {time.monotonic() - began:.0f} s\n{(folder / 'results.txt').read_text(encoding='utf-8')}")
    assert words in verdict.sentence, verdict
    return runs, verdict


def works(args):
    """Both versions get in. What they differ in is where the first page starts, and only that."""
    sites = {"usual-1": "after a tick", "ticks-1": "after a tick", "itself-1": "by itself"}
    runs, verdict = whole(args, "works", list(sites), "works")
    assert Counter(runs) == {(site, version, word): 2 for site, word in sites.items() for version in ("shipped", "in-view")}, runs
    assert "from the start it was let in on 6 of 6" in verdict.more, verdict
    # Where each page started, where it was pressed, and how many were asked for: nothing loaded one again.
    courses = {
        ("usual-1", "shipped"): ([False, False, True], [True], 4), ("usual-1", "in-view"): ([True] * 3, [True], 4),
        ("ticks-1", "shipped"): ([False], [True], 2), ("ticks-1", "in-view"): ([True], [True], 2),
        ("itself-1", "shipped"): ([False], [], 2), ("itself-1", "in-view"): ([True], [], 2),
    }
    for (site, version), course in courses.items():
        mine = [run[3:] for run in args.starts if run[:3] == ("works", site, version)]
        assert mine == [course] * 2, (site, version, mine)


def place(args):
    """Sites that mind where the page starts."""
    runs, verdict = whole(args, "place", ["minds-place-1", "minds-place-2"], "do not let")
    assert len(runs) == 8 and "has to be on the card from the start" in verdict.more, (runs, verdict)


def refused(args):
    runs, verdict = whole(args, "refused", ["refuses-1"], "do not let")
    assert {outcome for _, _, outcome in runs} == {"refused"} and "has to be" not in verdict.more, (runs, verdict)


def odd(args):
    """Sites that do other things, and the buttons on the card."""
    viewer = Viewer(args, "odd", ["blocked-1", "moved-1", "nobox-1", "gone-1"])
    viewer.start()
    asked = []
    for turn in range(4):
        viewer.until("the site without a box", lambda: viewer.lab.run and viewer.lab.run.site.startswith("nobox")
                     and viewer.lab.run.course.is_shown and viewer.run is viewer.lab.run, 60)
        run = viewer.lab.run
        if not turn:  # its page is offered to be loaded again, once somebody has waited for a box
            viewer.until("the offer", lambda: viewer.lab.again_button.winfo_manager(), 25)
            asked.append(viewer.server.requests["nobox-1"])
            viewer.picture("offer")
            viewer.lab.again_button.invoke()
            viewer.until("the page once more", lambda: viewer.server.requests["nobox-1"] == 2, 5)
            asked.append(viewer.server.requests["nobox-1"])
            viewer.pump(0.3)
            assert not viewer.lab.again_button.winfo_manager(), "The button stays"
        if turn != 1:  # nobody does anything on the second visit
            viewer.lab.skip_button.invoke()
        viewer.until("the next one", lambda run=run: viewer.lab.run is not run, 60)
    folder, _ = viewer.to_the_end()
    runs, _ = said(folder)
    print(f"\n== odd\n{(folder / 'results.txt').read_text(encoding='utf-8')}")
    assert asked == [1, 2], f"The page was loaded without the viewer: {asked}"
    assert Counter(outcome for site, _, outcome in runs if site == "nobox-1") == {"skipped": 3, "no tick": 1}, runs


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


SCENARIOS = {act.__name__: act for act in (works, place, refused, odd, stopped, closed)}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("helpers", type=Path)
    parser.add_argument("scenarios", nargs="*", choices=[*SCENARIOS, []])
    parser.add_argument("--unseen", action="store_true")
    parser.add_argument("--pictures", type=Path)
    args = parser.parse_args()
    if args.unseen:
        sys.exit(run_unseen([word for word in sys.argv[1:] if word != "--unseen"]))
    args.helpers, args.server = args.helpers.resolve(), StandInServer()
    args.starts, args.kept = [], []
    if args.pictures:
        args.pictures.mkdir(parents=True, exist_ok=True)
    left, top = USER32.GetSystemMetrics(76), USER32.GetSystemMetrics(77)
    USER32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    args.server.screens = (left, top, left + USER32.GetSystemMetrics(78), top + USER32.GetSystemMetrics(79))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as args.temporary:
        for name in args.scenarios or SCENARIOS:
            SCENARIOS[name](args)
    args.server.shutdown()
    print("\nThe test window did what it should", flush=True)
    os._exit(0)


if __name__ == "__main__":
    main()
