"""Exercise the check card of the native helper on a stand-in app window (Windows only).

Run with python scripts/check_verify_card.py path/to/cloudstream-verify.
Local pages only: it never contacts a real site.
"""

import argparse
import ctypes
import json
import subprocess
import tempfile
import time
import tkinter
from collections import defaultdict
from ctypes import wintypes
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Event, Thread

from check_verify_window import HOST, Helper, Page, visible_windows

USER32 = ctypes.windll.user32
GAP_RIGHT, GAP_BOTTOM, WIDTH, HEIGHT = 24, 30, 420, 320
SECOND = "second.localhost"
MEASURE_SECS = 3


class MeasuredPage(Page):
    """The challenge page of the window checks, which also reports how fast the browser runs it."""

    def do_POST(self):
        size = int(self.headers["Content-Length"])
        self.server.speed[self.path.rsplit("/", 1)[-1]] = json.loads(self.rfile.read(size))
        self.html("")

    def html(self, body, status=200, headers=None):
        if status == 403:
            mode = self.path.rsplit("/", 1)[-1]
            body += f"""<h1>Card fixture {mode}</h1><script>
            let frames = 0; const started = performance.now();
            (function count() {{ frames++; requestAnimationFrame(count); }})();
            setTimeout(() => fetch('/speed/{mode}', {{method: 'POST', body: JSON.stringify(
                {{frames, visibility: document.visibilityState}})}}), {MEASURE_SECS * 1000});
            </script>"""
        super().html(body, status, headers)


class AppWindow:
    """A plain window in the place of the app's."""

    def __init__(self):
        self.tk = tkinter.Tk()
        self.tk.title("Stand-in app window")
        self.tk.geometry("900x640+80+80")
        self.tk.configure(bg="#101729")
        self.pump(0.3)
        self.handle = USER32.GetAncestor(self.tk.winfo_id(), 2)

    def pump(self, seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.tk.update()
            time.sleep(0.01)

    def until(self, what, holds, seconds=12):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.pump(0.02)
            if holds():
                return
        raise AssertionError(f"Not within {seconds} s: {what}")

    def origin(self):
        corner = wintypes.POINT(0, 0)
        USER32.ClientToScreen(self.handle, ctypes.byref(corner))
        return (corner.x, corner.y)

    def card_area(self):
        area = wintypes.RECT()
        USER32.GetClientRect(self.handle, ctypes.byref(area))
        corner = wintypes.POINT(area.right, area.bottom)
        USER32.ClientToScreen(self.handle, ctypes.byref(corner))
        right, bottom = corner.x - GAP_RIGHT, corner.y - GAP_BOTTOM
        return (right - WIDTH, bottom - HEIGHT, right, bottom)


def area_of(handle):
    area = wintypes.RECT()
    USER32.GetWindowRect(handle, ctypes.byref(area))
    return (area.left, area.top, area.right, area.bottom)


def process_of(handle):
    pid = wintypes.DWORD()
    USER32.GetWindowThreadProcessId(handle, ctypes.byref(pid))
    return pid.value


def in_front(card, app):
    """True when `card` comes before `app` in the stacking order."""
    handle = USER32.GetTopWindow(None)
    while handle:
        if handle in (card, app):
            return handle == card
        handle = USER32.GetWindow(handle, 2)
    return False


def place(helper, app, visible=True):
    fields = (int(visible), app.handle, GAP_RIGHT, GAP_BOTTOM, WIDTH, HEIGHT)
    helper.send("card", *map(str, fields))


def ask(helper, name, host):
    url = f"http://{host}:{helper.server.server_port}/challenge/{name}"
    helper.send("verify", name, host, url, "GET", "0")


def shown_card(helper, app):
    app.until("one card", lambda: len(visible_windows(helper.proc.pid)) == 1)
    card, = visible_windows(helper.proc.pid)
    return card


def check_card(helper, app):
    server = helper.server
    USER32.SetForegroundWindow(app.handle)
    app.pump(0.2)
    place(helper, app)
    ask(helper, "same", HOST)
    card = shown_card(helper, app)
    app.until("the card's place", lambda: area_of(card) == app.card_area())
    # Somebody may be using this PC, so the keyboard may move on; it must not move to the card.
    taker = process_of(USER32.GetForegroundWindow())
    assert taker != helper.proc.pid, "The card took the keyboard"
    assert in_front(card, app.handle), "The card is behind the app"
    assert USER32.GetWindow(card, 4) == app.handle, "The card is not owned by the app"

    ask(helper, "second", SECOND)
    app.pump(1)
    assert visible_windows(helper.proc.pid) == {card}, "Two checks at once"

    app.tk.geometry("1000x700+160+130")
    app.until("the card follows the app", lambda: area_of(card) == app.card_area(), 2)
    app.tk.lift()
    app.pump(0.2)
    assert in_front(card, app.handle), "Raising the app covered the card"

    app.until("the page's speed", lambda: "same" in server.speed)
    speed = server.speed["same"]
    assert speed["visibility"] == "visible", speed
    assert speed["frames"] > 20 * MEASURE_SECS, f"The page is slowed down: {speed}"

    app.tk.iconify()
    app.until("minimised with the app", lambda: not visible_windows(helper.proc.pid))
    app.tk.deiconify()
    app.until("back with the app", lambda: visible_windows(helper.proc.pid) == {card})

    place(helper, app, visible=False)
    app.until("the card closed", lambda: not visible_windows(helper.proc.pid))
    place(helper, app)
    app.until("the card opened again", lambda: visible_windows(helper.proc.pid) == {card})

    server.ready["same"].set()
    next_card = None

    def moved_on():
        nonlocal next_card
        windows = visible_windows(helper.proc.pid) - {card}
        next_card = next(iter(windows), None)
        return next_card is not None and card not in visible_windows(helper.proc.pid)

    app.until("the next site's turn", moved_on)
    app.until("the next card's place", lambda: area_of(next_card) == app.card_area())
    server.ready["second"].set()
    app.until("no card left", lambda: not visible_windows(helper.proc.pid))
    for name in ("same", "second"):
        # The card closes first; the answer is written right after.
        answer = helper.folder / f"result-{name}.txt"
        app.until(f"the answer for {name}", answer.is_file)
        assert f"cookie=cf_clearance={name}\n" in helper.result(name)
    return speed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper", type=Path)
    args = parser.parse_args()
    USER32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    app = AppWindow()
    with (
        ThreadingHTTPServer((HOST, 0), MeasuredPage) as server,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary,
    ):
        server.ready, server.exposed, server.speed = defaultdict(Event), Event(), {}
        Thread(target=server.serve_forever, daemon=True).start()
        folder = Path(temporary)
        command = [
            args.helper.resolve(), "--exchange", folder, "--profile", folder / "profile",
            "--resolve-profiles", folder / "resolve_profiles", "--debug",
        ]
        with subprocess.Popen(
            command, cwd=folder, creationflags=subprocess.CREATE_NO_WINDOW, text=True,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8",
        ) as proc:
            helper = Helper(proc, folder, server)
            try:
                speed = check_card(helper, app)
            except Exception:
                print("".join(helper.logs))
                raise
            finally:
                proc.stdin.close()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                server.shutdown()
    print(f"Check card passed; the page drew {speed['frames']} frames in {MEASURE_SECS} s")


if __name__ == "__main__":
    main()
