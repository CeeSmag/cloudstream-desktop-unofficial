"""A test window for site checks: the same real sites in several versions of `cloudstream-verify`, one after another,
ticked by the person who runs it, and a table at the end (Windows only).

    python scripts/check_lab.py --helpers <folder> --sites <sites.txt> [--results <folder>] [--used-browser <folder>]

It works apart from the app. <sites.txt> has one address a line; <helpers> has three folders, each with a
cloudstream-verify.exe and WebView2Loader.dll:

* before: built from commit 33bc010, the last one before checks ran out of sight;
* now: `cargo build --release -p cloudflare_window`, as shipped;
* lab: the same with `--features check-lab`, which can leave out parts of what a check adds to a page.

Nothing is sent to any site before Start is pressed, and nothing in a page is ever pressed or answered by this
script. Every run has an empty browser of its own, which is deleted afterwards; the last part uses a copy of the
app's own browser data (<used-browser>), which is deleted as well. What each version means and which one comes next
is in check_lab_plan.py; scripts/check_lab_try.py tries this window out with made-up sites on this PC.
"""

import argparse
import ctypes
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tkinter
import traceback
from ctypes import wintypes
from dataclasses import asdict
from pathlib import Path
from threading import Thread
from tkinter import messagebox, ttk

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_lab_plan import (  # noqa: E402
    BROKEN, HEADS, MAX_REFUSED, REFUSED, SKIPPED, VERSIONS, Course, Plan, Result, clean, read_sites, rows, summary, table,
)
from check_verify_card import USER32, on_screen  # noqa: E402
from check_verify_window import Helper, read_exchanged  # noqa: E402
from measure_site_checks import KERNEL, ProcessEntry  # noqa: E402

PROGRAM, LOADER = "cloudstream-verify.exe", "WebView2Loader.dll"
APP_PROGRAMS = ("cloudstream.exe", PROGRAM)
FOLDER_NAME = "cs-check-lab-"
SETTINGS = ("CS_CHECK_LAB_WITHOUT", "CS_VERIFY_GPU", "CS_WEBVIEW2_GPU", "CS_WEBVIEW2_EXTRA_ARGS")

STEP_MS = 15
START_SECS = 25  # until the site's first answer
QUIET_SECS = 40  # without a new page, box or tick
RUN_SECS = 150
END_SECS = 5  # a helper that does not end by itself by then is stopped
PAUSE_SECS = 0.9  # the word on how a run went stays this long
MAX_MOVES = 2  # to other addresses, as the app follows them

# As the app's card (`check_card_layout.rs`), in logical pixels.
CARD_WIDTH, CARD_HEIGHT, MARGIN, INSET, HEADER = 420, 330, 24, 8, 48
WINDOW = (960, 640)
BACK, CARD, TEXT, MUTED, ACCENT = "#101729", "#1b2540", "#e8ecf6", "#9aa5bf", "#8fb4ff"


# --- a run: one version meets one site ------------------------------------------------------------


class MouseWatch:
    """Tells of presses on the card. It looks at the state of the mouse; it never presses anything."""

    KEYS = (0x01, 0x20)  # the left button and the space bar, which ticks a box that has the keyboard

    def __init__(self):
        USER32.WindowFromPoint.argtypes, USER32.WindowFromPoint.restype = [wintypes.POINT], wintypes.HWND
        self.down = {key: True for key in self.KEYS}

    def pressed(self, helper):
        """True when the viewer pressed in one of the helper's windows since the last look."""
        is_pressed = False
        for key in self.KEYS:
            is_down = bool(USER32.GetAsyncKeyState(key) & 0x8000)
            if is_down and not self.down[key]:
                is_pressed |= self._target(key) in on_screen(helper)
            self.down[key] = is_down
        return is_pressed

    def _target(self, key):
        if key != 0x01:
            return USER32.GetForegroundWindow()
        spot = wintypes.POINT()
        USER32.GetCursorPos(ctypes.byref(spot))
        return self.window_at(spot)

    @staticmethod
    def window_at(spot):
        """The program's window at `spot`; the browser's own ones lie inside it."""
        return USER32.GetAncestor(USER32.WindowFromPoint(spot), 2)


class Run:
    """One helper with a browser of its own and the site it meets."""

    def __init__(self, number, site, address, version, helpers, folder, card, mouse):
        self.number, self.site, self.address, self.version = number, site, address, version
        self.folder, self.card, self.mouse = folder, card, mouse
        self.course = Course(version.hears_boxes)
        self.began = self.moved = time.monotonic()
        self.asked, self.read, self.moves, self.ended = "", 0, 0, None
        self.lines = []
        folder.mkdir(exist_ok=True)
        env = {name: value for name, value in os.environ.items() if name not in SETTINGS}
        if version.without:
            env["CS_CHECK_LAB_WITHOUT"] = ",".join(version.without)
        self.proc = subprocess.Popen(
            [helpers / version.helper / PROGRAM, "--exchange", folder, "--profile", folder / "browser",
             "--resolve-profiles", folder / "resolve_profiles", "--debug"],
            cwd=folder, env=env, creationflags=subprocess.CREATE_NO_WINDOW, text=True, encoding="utf-8",
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        )
        self.helper = Helper(self.proc, folder, None)

    def step(self):
        """Looks at what happened; the run's Result once it has one."""
        now = time.monotonic()
        self._hear(now)
        if self.course.is_shown and self.mouse.pressed(self.helper) and self.course.press():
            self.moved = now
        if self.course.refused >= MAX_REFUSED:
            return self._result(REFUSED)
        while not self.helper.statuses.empty():
            status = self.helper.statuses.get()
            if status[0] == "passed" and status[2] == self.asked:
                return self._passed(now)
            if status[0] == "failed" and status[2] == self.asked:
                return self._result(*self.course.failed(status[3] if len(status) > 3 else ""))
        if self.proc.poll() is not None:
            return self._result(BROKEN, "the check program ended")
        if not self.asked:
            return self._ask_first(now)
        quiet = QUIET_SECS if self.course.pages else START_SECS
        if now - self.moved > quiet or now - self.began > RUN_SECS:
            return self._result(*self.course.ran_out())
        return None

    def _hear(self, now):
        while self.read < len(self.helper.logs):
            line = self.helper.logs[self.read].rstrip()
            self.read += 1
            self.lines.append(clean(line))
            if self.course.hear(line):
                self.moved = now

    def _ask_first(self, now):
        """Nothing goes to the site before the helper has said that it leaves out what it should."""
        if self.version.without and self.course.without is None:
            return self._result(BROKEN, "the check program did not say what it leaves out") if now - self.began > END_SECS else None
        if (self.course.without or "") != ",".join(self.version.without):
            return self._result(BROKEN, f"the check program leaves out [{self.course.without}]")
        self.helper.send("card", *map(str, (1, *self.card)))
        self._ask(self.address, now)
        return None

    def _ask(self, address, now):
        self.asked, self.moved = f"run{self.number}-{self.moves}", now
        host = re.sub(r"^\w+://|[:/?#].*$", "", address)
        self.helper.send("verify", self.asked, host, address, "GET", "0")

    def _passed(self, now):
        """The site let the browser in, or leads to another address, where the check may be."""
        answer = read_exchanged(self.folder / f"result-{self.asked}.txt") or ""
        leads = re.search(r"^location=(https?://\S+)$", answer, re.M)
        if "transport=redirect\n" in answer and leads and self.moves < MAX_MOVES:
            self.moves += 1
            self._ask(leads[1], now)
            return None
        return self._result(self.course.passed())

    def _result(self, outcome, note=""):
        course, moved = self.course, "leads to another address" if self.moves else ""
        return Result(
            self.site, self.version.key, outcome, course.ticks, len(course.pages), course.refused,
            round(time.monotonic() - self.began, 1), course.boxes if course.hears_boxes else None,
            "; ".join(filter(None, (note, moved))),
        )

    def end(self):
        """Has the helper end; it does so when its input closes."""
        self.ended = time.monotonic()
        try:
            self.proc.stdin.close()
        except OSError:
            pass  # it has ended already

    def has_ended(self):
        """True once the helper is gone. Its card belongs to this window, which has to go on answering until then."""
        if self.proc.poll() is None and time.monotonic() - self.ended > END_SECS:
            self.proc.kill()
        return self.proc.poll() is not None

    def finish(self):
        """What the helper still said, once it is gone."""
        self.helper.reader.join(1)
        self._hear(time.monotonic())
        self.proc.stdout.close()


# --- folders and the app --------------------------------------------------------------------------


def delete(folder, seconds=30):
    """Deletes a browser's folder. The browser lets go of it a moment after its helper has ended."""
    end = time.monotonic() + seconds
    while folder.exists():
        shutil.rmtree(folder, ignore_errors=True)
        if not folder.exists() or time.monotonic() > end:
            return
        time.sleep(0.2)


def is_ours(folder):
    return folder.name.startswith(FOLDER_NAME) and folder.parent.resolve() == Path(tempfile.gettempdir()).resolve()


def sweep():
    """Deletes what a test left that ended with the PC. A folder that is in use cannot be renamed."""
    for folder in Path(tempfile.gettempdir()).glob(f"{FOLDER_NAME}*"):
        try:
            delete(folder.rename(folder.with_name(f"{FOLDER_NAME}old-{time.time_ns()}")), 5)
        except OSError:
            continue


def start_cleaner(root):
    """A process that deletes `root` when this one is gone, however that came about."""
    program = Path(sys.executable)
    return subprocess.Popen([program, Path(__file__).resolve(), "--clean", root], stdin=subprocess.PIPE,
                            creationflags=subprocess.CREATE_NO_WINDOW, cwd=tempfile.gettempdir())


def running_programs():
    """The names of all programs that run, in small letters."""
    snapshot = wintypes.HANDLE(KERNEL.CreateToolhelp32Snapshot(2, 0))
    entry, names = ProcessEntry(size=ctypes.sizeof(ProcessEntry)), set()
    more = KERNEL.Process32FirstW(snapshot, ctypes.byref(entry))
    while more:
        names.add(entry.name.lower())
        more = KERNEL.Process32NextW(snapshot, ctypes.byref(entry))
    KERNEL.CloseHandle(snapshot)
    return names


def is_app_open():
    return any(name in running_programs() for name in APP_PROGRAMS)


def is_windows_dark():
    """Whether Windows asks pages for dark ones anyway."""
    import winreg

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize") as key:
            return winreg.QueryValueEx(key, "AppsUseLightTheme")[0] == 0
    except OSError:
        return False


# --- the window -----------------------------------------------------------------------------------


def short(text, width):
    """`text` cut to what a place of `width` holds. The files have it in full."""
    most = int(width / 7)
    return text if len(text) <= most else f"{text[:most - 1]}…"


class Lab:
    """The window, the run under way and the plan."""

    def __init__(self, helpers, sites, results, used_browser, mouse=None):
        USER32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
        self.helpers, self.sites, self.results, self.used_browser = helpers, sites, results, used_browser
        self.mouse = mouse or MouseWatch()
        self.tk = tkinter.Tk()
        self.tk.withdraw()
        self.scale = USER32.GetDpiForSystem() / 96
        self.tk.tk.call("tk", "scaling", self.scale * 96 / 72)
        self.tk.title("Site check test")
        self.tk.configure(bg=BACK)
        width, height = map(self.px, WINDOW)
        left, top = (self.tk.winfo_screenwidth() - width) // 2, max(0, (self.tk.winfo_screenheight() - height) // 2 - self.px(30))
        self.tk.geometry(f"{width}x{height}+{left}+{top}")
        self.tk.resizable(False, False)
        self.tk.protocol("WM_DELETE_WINDOW", self.close)
        self.tk.report_callback_exception = self.broke
        self.root = Path(tempfile.mkdtemp(prefix=FOLDER_NAME))
        self.in_use = open(self.root / "in-use", "w", encoding="utf-8")  # noqa: SIM115 - held open as long as the window
        self.cleaner = start_cleaner(self.root)
        self.plan = self.run = self.result = self.copying = None
        self.stopped = self.closing = False
        self.notes, self.logs = [], {}
        self.folder, self.started = None, ""
        self.show_start()
        self.tk.deiconify()

    def px(self, length):
        return round(length * self.scale)

    # What is on it.

    def clear(self):
        for part in self.tk.winfo_children():
            part.destroy()

    def label(self, parent, text="", size=11, color=TEXT, weight="normal", width=None, back=BACK):
        return tkinter.Label(parent, text=text, font=("Segoe UI", size, weight), fg=color, bg=back, justify="left",
                             anchor="w", wraplength=self.px(width) if width else 0)

    def button(self, parent, text, act, is_main=False):
        return tkinter.Button(parent, text=text, command=act, font=("Segoe UI", 10, "bold" if is_main else "normal"), bd=0,
                              fg=BACK if is_main else TEXT, bg=ACCENT if is_main else "#33405f", activebackground=TEXT,
                              activeforeground=BACK, padx=self.px(14), pady=self.px(5), cursor="hand2")

    def show_start(self):
        self.clear()
        page = tkinter.Frame(self.tk, bg=BACK)
        page.place(x=self.px(40), y=self.px(32), width=self.px(WINDOW[0] - 80), height=self.px(WINDOW[1] - 56))
        self.label(page, "Site check test", 20, weight="bold").pack(anchor="w")
        count = len(self.sites)
        parts = (
            "This finds out why some sites refuse your tick.",
            f"It opens {'one site' if count == 1 else f'{count} sites'} from your list, first in the old check program and in the "
            "present one, then in a few others if the two do not agree. That takes about five minutes.",
            "What you do: when a box appears in the card at the bottom right, tick it, as in the app. Only the box, nothing else "
            "on the page. If no box appears, just wait; the test goes on by itself.",
            "Leave the VPN as it is now until the end, or the answers cannot be compared. Close the CloudStream app before you "
            "start.",
            "Every run uses an empty browser. For the last part, the app's own browser data is copied; it is only read. All of it "
            "is deleted at the end. No password, cookie or address of yours is kept in the results.",
        )
        for part in parts:
            self.label(page, part, 11, TEXT if part is not parts[-1] else MUTED, width=WINDOW[0] - 90).pack(anchor="w", pady=(self.px(12), 0))
        self.warning = self.label(page, "", 11, "#ffc36b", width=WINDOW[0] - 90)
        self.warning.pack(anchor="w", pady=(self.px(14), 0))
        self.start_button = self.button(page, "Start", self.start, is_main=True)
        self.start_button.pack(anchor="w", pady=(self.px(18), 0))
        self.look_around()

    def problem(self):
        """What stands in the way of a start."""
        if not self.sites:
            return "The list of sites is empty or missing."
        for name in {version.helper for version in VERSIONS.values()}:
            for file in (PROGRAM, LOADER):
                if not (self.helpers / name / file).is_file():
                    return f"A check program is missing: {name}\\{file}"
        return ""

    def look_around(self):
        """Keeps the start page's warning up to date."""
        if self.plan or self.closing:
            return
        problem = self.problem()
        is_open = not problem and is_app_open()
        self.warning.configure(text=problem or ("CloudStream is open. Close it first, or the part with its own browser data is left out."
                                                if is_open else ""))
        self.start_button.configure(state="disabled" if problem else "normal")
        self.tk.after(1000, self.look_around)

    def show_card(self):
        self.clear()
        page = tkinter.Frame(self.tk, bg=BACK)
        page.place(x=self.px(40), y=self.px(32), width=self.px(410), height=self.px(WINDOW[1] - 56))
        self.label(page, "Site check test", 20, weight="bold").pack(anchor="w")
        self.why = self.label(page, "", 11, width=400)
        self.why.pack(anchor="w", pady=(self.px(12), 0))
        self.label(page, "Tick the box in the card when there is one. Only the box, nothing else on the page.\n\nIf there is none, "
                         "just wait: the next one comes by itself.", 11, MUTED, width=400).pack(anchor="w", pady=(self.px(14), 0))
        self.bar = tkinter.Canvas(page, height=self.px(6), width=self.px(380), bg=CARD, highlightthickness=0)
        self.bar.pack(anchor="w", pady=(self.px(22), 0))

        frame = tkinter.Frame(self.tk, bg=CARD)
        width, height = CARD_WIDTH + 2 * INSET, CARD_HEIGHT + 2 * INSET + HEADER
        frame.place(x=self.px(WINDOW[0] - MARGIN - width), y=self.px(WINDOW[1] - MARGIN - height), width=self.px(width),
                    height=self.px(height))
        buttons = tkinter.Frame(frame, bg=CARD)
        buttons.place(relx=1, x=-self.px(INSET), y=self.px(INSET + 5), anchor="ne")
        self.skip_button = self.button(buttons, "Skip", self.skip)
        self.skip_button.pack(side="left")
        self.stop_button = self.button(buttons, "Stop", self.stop)
        self.stop_button.pack(side="left", padx=(self.px(8), 0))
        names = tkinter.Frame(frame, bg=CARD)
        names.place(x=self.px(INSET + 4), y=self.px(INSET - 2), width=self.px(CARD_WIDTH - 170), height=self.px(HEADER))
        self.name = self.label(names, "", 11, weight="bold", back=CARD)
        self.name.pack(anchor="w")
        self.hint = self.label(names, "", 9, MUTED, back=CARD)
        self.hint.pack(anchor="w")
        self.word = tkinter.Label(frame, text="", font=("Segoe UI", 13), fg=MUTED, bg=CARD, wraplength=self.px(CARD_WIDTH - 60))
        self.word.place(x=self.px(INSET), y=self.px(INSET + HEADER), width=self.px(CARD_WIDTH), height=self.px(CARD_HEIGHT))

    def show_progress(self, site):
        number, count = self.plan.progress()
        self.name.configure(text=short(site, CARD_WIDTH - 220))
        self.hint.configure(text=f"{number} of {count}")
        self.bar.delete("all")
        self.bar.create_rectangle(0, 0, self.px(380) * (number - 1) / count, self.px(6), fill=ACCENT, width=0)
        self.why.configure(text={
            "pair": "Every site is opened twice: in the old check program and in the present one.",
            "used": "Both programs get in. Now the present one with a copy of the app's own browser data.",
            "singles": "The two programs do not agree. Now the present one without one change at a time.",
            "together": "No single change explains it. Now without all of them.",
        }.get(self.plan.stage, "Last part: once more, to be sure."))

    # What happens.

    def start(self):
        if self.problem():
            return
        self.is_dark = is_windows_dark()
        if self.is_dark:
            self.notes.append(f"Left out: \"{VERSIONS['no-dark'].title}\". Windows is set to dark here, so pages are dark either way.")
        self.started = time.strftime("%Y-%m-%d %H.%M.%S")
        self.plan = Plan(self.sites, self.is_dark)
        self.show_card()
        self.guarded(self.go_on)

    def guarded(self, act):
        self.tk.after(STEP_MS, act)

    def go_on(self):
        """Starts the next run, or shows the results."""
        if self.closing:
            return self.leave()
        following = None if self.stopped else self.plan.next()
        if following is None:
            return self.show_results()
        site, key = following
        self.show_progress(site)
        version = VERSIONS[key]
        folder = self.root / f"run{len(self.plan.results) + 1}"
        if version.used_browser and not self.bring_browser(folder):
            return None
        self.word.configure(text="One moment…")
        place = self.px(MARGIN + INSET)
        handle = USER32.GetAncestor(self.tk.winfo_id(), 2)
        card = (handle, place, place, self.px(CARD_WIDTH), self.px(CARD_HEIGHT))
        self.result = None
        self.run = Run(len(self.plan.results) + 1, site, self.sites[site], version, self.helpers, folder, card, self.mouse)
        self.guarded(self.watch)
        return None

    def bring_browser(self, folder):
        """Copies the app's browser data for one run. False while that goes on, or when it is left out."""
        if self.copying is None:
            if is_app_open():
                return self.leave_out("CloudStream was open")
            if not self.used_browser.is_dir():
                return self.leave_out("there is none in its usual place")
            self.word.configure(text="Copying the app's browser data…")
            self.copying = {"to": folder, "error": None}
            self.copying["thread"] = Thread(target=self.copy_browser, args=(folder, self.copying), daemon=True)
            self.copying["thread"].start()
        if self.copying["thread"].is_alive():
            self.tk.after(100, self.go_on)
            return False
        error, self.copying = self.copying["error"], None
        return self.leave_out(error) if error else True

    def copy_browser(self, folder, copying):
        """The original is only read. The first copy serves the later runs, so that all of them begin alike."""
        first = self.root / "used-browser"
        try:
            if not first.exists():
                shutil.copytree(self.used_browser, first)
            shutil.copytree(first, folder / "browser")
        except (OSError, shutil.Error) as error:
            copying["error"] = f"it could not be copied ({type(error).__name__})"

    def leave_out(self, why):
        self.notes.append(f"Left out: \"{VERSIONS['used'].title}\", because {why}.")
        self.plan.leave_out_used()
        self.guarded(self.go_on)
        return False

    def watch(self):
        """Follows the run under way until it has a result and its helper is gone."""
        run = self.run
        if self.result is None:
            self.result = run.step()
            self.word.configure(text="The page is being loaded…" if not run.course.pages else
                                "The site checks the browser by itself. There is nothing to do yet." if not run.course.is_shown
                                else "The site is looking at the answer…")
            if self.stopped or self.closing:
                self.result = self.result or run._result(SKIPPED, "stopped")
            if self.result:
                self.finished_at = time.monotonic()
                self.word.configure(text={True: "The site let this one in.", False: "The site did not let this one in."}.get(
                    self.result.is_in, "Nothing to compare here: " + self.result.outcome + "."))
                run.end()
        elif run.has_ended() and (self.stopped or self.closing or time.monotonic() - self.finished_at > PAUSE_SECS):
            run.finish()
            Thread(target=delete, args=(run.folder,), daemon=True).start()
            self.logs[f"{run.number:02}-{run.version.key}-{re.sub(r'[^\w.-]', '_', run.site)}.txt"] = run.lines
            if not (self.stopped or self.closing) or self.result.outcome != SKIPPED:
                self.plan.add(self.result)
            self.run = None
            return self.guarded(self.go_on)
        return self.guarded(self.watch)

    def skip(self):
        if self.run and self.result is None:
            self.result = self.run._result(SKIPPED)
            self.finished_at = time.monotonic()
            self.word.configure(text="Skipped.")
            self.run.end()

    def stop(self):
        self.stopped = True
        for button in (self.skip_button, self.stop_button):
            button.configure(state="disabled")

    def close(self):
        """The window closes once the helper is gone, whose card belongs to it."""
        self.closing = True
        if self.plan is None or self.folder:
            self.leave()

    def broke(self, *error):
        """A mistake in this script ends the test; it does not go on half-way."""
        text = "".join(traceback.format_exception(*error))
        if self.run:
            self.run.proc.kill()
        if sys.stderr:
            sys.stderr.write(text)
        messagebox.showerror("Site check test", f"The test had to end because of a mistake in it.\n\n{clean(text)[-900:]}")
        self.plan = None
        self.leave()

    def leave(self):
        if self.plan and self.plan.results and not self.folder:
            self.write_results()
        self.tk.destroy()
        self.in_use.close()
        self.cleaner.stdin.close()  # it deletes what is left

    # The results.

    def verdict(self):
        return self.plan.verdict(self.stopped or self.closing)

    def write_results(self):
        self.folder = self.results / self.started
        (self.folder / "logs").mkdir(parents=True)
        verdict, results = self.verdict(), self.plan.results
        parts = [verdict.sentence, verdict.more, "", table(("Program", "Runs", "Let in", "Not let in", "No answer"), summary(results)), "",
                 table(HEADS, rows(results)), "", *self.notes]
        (self.folder / "results.txt").write_text("\n".join(parts) + "\n", encoding="utf-8")
        programs = {version.key: hashlib.sha256((self.helpers / version.helper / PROGRAM).read_bytes()).hexdigest()
                    for version in VERSIONS.values()}
        facts = {"started": self.started, "answer": asdict(verdict), "stopped": self.stopped or self.closing, "notes": self.notes,
                 "windows_dark": self.is_dark, "scale": self.scale, "runs": [asdict(result) for result in results],
                 "programs": {key: {"title": VERSIONS[key].title, "without": VERSIONS[key].without, "sha256": digest}
                              for key, digest in programs.items()}}
        (self.folder / "results.json").write_text(json.dumps(facts, indent=2), encoding="utf-8")
        for name, lines in self.logs.items():
            (self.folder / "logs" / name).write_text("\n".join(lines) + "\n", encoding="utf-8")

    def show_results(self):
        self.write_results()
        self.clear()
        verdict, results = self.verdict(), self.plan.results
        page = tkinter.Frame(self.tk, bg=BACK)
        page.place(x=self.px(28), y=self.px(22), width=self.px(WINDOW[0] - 56), height=self.px(WINDOW[1] - 40))
        buttons = tkinter.Frame(page, bg=BACK)
        buttons.pack(side="bottom", fill="x", pady=(self.px(12), 0))
        self.button(buttons, "Close", self.close, is_main=True).pack(side="right")
        self.button(buttons, "Open the results folder", lambda: os.startfile(self.folder)).pack(side="right", padx=self.px(10))
        self.label(page, verdict.sentence, 15, weight="bold", width=WINDOW[0] - 70).pack(anchor="w")
        self.label(page, " ".join((verdict.more, *self.notes)), 10, MUTED, width=WINDOW[0] - 70).pack(anchor="w", pady=(self.px(6), self.px(12)))
        self.grid(page, ("Program", "Runs", "Let in", "Not let in", "No answer"), summary(results), (400, 100, 100, 110, 110), len(summary(results)))
        self.tk.update_idletasks()
        gaps_and_heads = self.px(64)
        room = buttons.winfo_y() - max(part.winfo_y() + part.winfo_height() for part in page.winfo_children() if part is not buttons)
        self.grid(page, HEADS, rows(results), (40, 185, 250, 50, 55, 65, 240), max(3, (room - gaps_and_heads) // self.px(24)))
        return None

    def grid(self, page, heads, lines, widths, height):
        """A table with room for `height` lines; it can be scrolled when there are more."""
        style = ttk.Style(self.tk)
        style.theme_use("clam")
        style.configure("Treeview", background=CARD, fieldbackground=CARD, foreground=TEXT, borderwidth=0, font=("Segoe UI", 10),
                        rowheight=self.px(24))
        style.configure("Treeview.Heading", background="#33405f", foreground=TEXT, font=("Segoe UI", 10, "bold"), relief="flat")
        style.map("Treeview", background=[("selected", "#33405f")], foreground=[("selected", TEXT)])
        holder = tkinter.Frame(page, bg=BACK)
        holder.pack(fill="x", pady=(0, self.px(12)))
        view = ttk.Treeview(holder, columns=heads, show="headings", height=height, selectmode="browse")
        for head, width in zip(heads, widths):
            view.heading(head, text=head, anchor="w")
            view.column(head, width=self.px(width), minwidth=self.px(width), anchor="w", stretch=head == heads[-1])
        for line in lines:
            view.insert("", "end", values=[short(str(word), width) for word, width in zip(line, widths)])
        if len(lines) > height:
            bar = ttk.Scrollbar(holder, orient="vertical", command=view.yview)
            view.configure(yscrollcommand=bar.set)
            bar.pack(side="right", fill="y")
        view.pack(side="left", fill="both", expand=True)


def main():
    if sys.argv[1:2] == ["--clean"]:
        sys.stdin.read()  # until the window's process is gone
        folder = Path(sys.argv[2])
        if is_ours(folder):
            delete(folder, 60)
        return
    data = Path(os.environ.get("LOCALAPPDATA", Path.home())) / "CloudStreamRs" / "cloudflare_browser"
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--helpers", type=Path, required=True)
    parser.add_argument("--sites", type=Path, required=True)
    parser.add_argument("--results", type=Path, default=Path("target/check-lab/results"))
    parser.add_argument("--used-browser", type=Path, default=data)
    args = parser.parse_args()
    sweep()
    sites = read_sites(args.sites.read_text(encoding="utf-8")) if args.sites.is_file() else {}
    lab = Lab(args.helpers.resolve(), sites, args.results.resolve(), args.used_browser)
    lab.tk.mainloop()
    os._exit(0)  # Tk must not be taken down by one of the threads that still delete; the cleaner does the rest


if __name__ == "__main__":
    main()
