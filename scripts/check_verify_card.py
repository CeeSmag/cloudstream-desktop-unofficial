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
STRICT = "strict.localhost"
MEASURE_SECS = 3


class MeasuredPage(Page):
    """The challenge page of the window checks, which also reports how fast the browser runs it.

    Its box is far down the page and wants a click with the words of Cloudflare's widget.
    """

    def do_GET(self):
        kind, _, name = self.path.strip("/").partition("/")
        if kind != "told":
            return super().do_GET()
        if self.server.reload[name].is_set():
            self.server.reload[name].clear()
            return self.html("reload")
        self.html("box" if self.server.box[name].is_set() else "")

    def do_POST(self):
        size = int(self.headers["Content-Length"])
        kind, _, name = self.path.strip("/").partition("/")
        value = json.loads(self.rfile.read(size))
        if kind == "began":
            self.server.began[name].append(value)
        else:
            getattr(self.server, kind)[name] = value
        self.html("")

    def html(self, body, status=200, headers=None):
        if status == 403:
            mode = self.path.rsplit("/", 1)[-1]
            body += f"""<h1>Card fixture {mode}</h1>
            <div id="box" style="margin: 300vh 0; height: 65px; background: orange">
            <input type="hidden" name="cf-turnstile-response"></div><script>
            fetch('/began/{mode}', {{method: 'POST', body: JSON.stringify(
                [screenX, screenY].map(side => side * devicePixelRatio))}});
            let frames = 0; const started = performance.now();
            (function count() {{ frames++; requestAnimationFrame(count); }})();
            setTimeout(() => fetch('/speed/{mode}', {{method: 'POST', body: JSON.stringify(
                {{frames, visibility: document.visibilityState}})}}), {MEASURE_SECS * 1000});
            const widgetSays = (event) => window.dispatchEvent(new MessageEvent('message', {{
                origin: 'https://challenges.cloudflare.com', data: {{event}}}}));
            let told = false;
            setInterval(async () => {{
                const word = await (await fetch('/told/{mode}')).text();
                if (word === 'reload') {{
                    widgetSays('interactiveEnd');
                    location.reload();
                }}
                if (word === 'box' && !told) {{
                    told = true;
                    widgetSays('interactiveBegin');
                }}
                if (told) {{
                    const {{top, bottom}} = document.getElementById('box').getBoundingClientRect();
                    fetch('/looks/{mode}', {{method: 'POST', body: JSON.stringify(
                        {{visibility: document.visibilityState, inView: top >= 0 && bottom <= innerHeight, height: innerHeight,
                        place: [screenX, screenY].map(side => side * devicePixelRatio),
                        dark: matchMedia('(prefers-color-scheme: dark)').matches}})}});
                }}
            }}, 30);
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


def place(helper, app, visible=True, height=HEIGHT):
    fields = (int(visible), app.handle, GAP_RIGHT, GAP_BOTTOM, WIDTH, height)
    helper.send("card", *map(str, fields))


def ask(helper, name, host):
    url = f"http://{host}:{helper.server.server_port}/challenge/{name}"
    helper.send("verify", name, host, url, "GET", "0")


def on_screen(helper):
    """The helper's windows of which something is on a screen."""
    left, top = USER32.GetSystemMetrics(76), USER32.GetSystemMetrics(77)
    right, bottom = left + USER32.GetSystemMetrics(78), top + USER32.GetSystemMetrics(79)
    seen = set()
    for window in visible_windows(helper.proc.pid):
        area = area_of(window)
        if area[2] > left and area[3] > top and area[0] < right and area[1] < bottom:
            seen.add(window)
    return seen


def shown_card(helper, app):
    app.until("one card", lambda: len(on_screen(helper)) == 1)
    card, = on_screen(helper)
    return card


def answered(helper, app, name):
    # The window closes first; the answer is written right after.
    app.until(f"the answer for {name}", (helper.folder / f"result-{name}.txt").is_file)
    assert f"cookie=cf_clearance={name}\n" in helper.result(name)


def told(helper, word, name):
    return any(line.split("\t")[::2] == [word, f"{name}\n"] for line in helper.logs)


def check_unseen(helper, app):
    """Checks that need nobody run at full speed, side by side, and are never seen."""
    server = helper.server
    USER32.SetForegroundWindow(app.handle)
    app.pump(0.2)
    place(helper, app)
    ask(helper, "same", HOST)
    ask(helper, "second", SECOND)
    end = time.monotonic() + 12
    while not {"same", "second"} <= server.speed.keys():
        app.pump(0.01)
        assert not on_screen(helper), "A check that needs nobody is on screen"
        assert time.monotonic() < end, "The pages do not run"
    for name, speed in server.speed.items():
        assert speed["visibility"] == "visible", (name, speed)
        assert speed["frames"] > 20 * MEASURE_SECS, f"{name} is slowed down: {speed}"
        assert told(helper, "checking", name), f"The app was not told that {name} runs"
        assert not told(helper, "needs-input", name)
    # Somebody may be using this PC, so the keyboard may move on; it must not move to a check.
    taker = process_of(USER32.GetForegroundWindow())
    assert taker != helper.proc.pid, "A check took the keyboard"
    return dict(server.speed)


def check_rests(helper, app, name, expected):
    """The page of `name` knows whether anybody sees it."""
    wanted, looks = "hidden" if expected else "visible", helper.server.looks
    app.until(f"{name} is {wanted}", lambda: looks.get(name, {}).get("visibility") == wanted, 4)


def check_card(helper, app):
    """A box opens the card, which follows the app and closes when the page goes."""
    server = helper.server
    server.box["same"].set()
    started = time.monotonic()
    card = shown_card(helper, app)
    waited = time.monotonic() - started
    assert told(helper, "needs-input", "same"), helper.logs[-5:]
    app.until("the word that it is shown", lambda: told(helper, "shown", "same"), 1)
    app.until("the card's place", lambda: area_of(card) == app.card_area(), 1)
    taker = process_of(USER32.GetForegroundWindow())
    assert taker != helper.proc.pid, "The card took the keyboard"
    assert in_front(card, app.handle), "The card is behind the app"
    assert USER32.GetWindow(card, 4) == app.handle, "The card is not owned by the app"

    server.box["second"].set()
    app.pump(0.6)
    assert on_screen(helper) == {card}, "Two checks at once"
    # Its page has nothing to do until the viewer sees it, so the browser may pause it.
    check_rests(helper, app, "second", True)
    check_rests(helper, app, "same", False)

    app.tk.geometry("1000x700+160+130")
    app.until("the card follows the app", lambda: area_of(card) == app.card_area(), 2)
    app.tk.lift()
    app.pump(0.2)
    assert in_front(card, app.handle), "Raising the app covered the card"

    app.tk.iconify()
    app.until("minimised with the app", lambda: not on_screen(helper))
    check_rests(helper, app, "same", True)
    app.tk.deiconify()
    app.until("back with the app", lambda: on_screen(helper) == {card})
    app.until("back in its place", lambda: area_of(card) == app.card_area(), 2)

    place(helper, app, visible=False)
    app.until("the card closed", lambda: not on_screen(helper))
    check_rests(helper, app, "same", True)
    place(helper, app)
    app.until("the card opened again", lambda: on_screen(helper) == {card})
    check_rests(helper, app, "same", False)
    return card, waited


def check_place(helper, app, card):
    """The page knows where on the screen it is. One that takes itself to be elsewhere gets presses
    that do not fit, and Cloudflare then asks for its box again and again."""
    looks = helper.server.looks

    def knows():
        page, real = looks.get("same", {}).get("place"), area_of(card)[:2]
        return page and all(abs(one - other) <= 2 for one, other in zip(page, real))

    app.until("the page knows its place on the card", knows, 2)
    app.tk.geometry("1000x700+220+170")
    app.until("the card follows the app", lambda: area_of(card) == app.card_area(), 2)
    app.until("the page knows that it moved with the app", knows, 2)


def check_looks(helper, app):
    """The box is in view, also after the card changed its size, and the page is a dark one."""
    looks, seen = helper.server.looks, []
    for height in (HEIGHT, HEIGHT + 180, HEIGHT):
        place(helper, app, height=height)
        looks.clear()
        app.until("the box in view", lambda: looks.get("same", {}).get("inView"), 2)
        app.pump(0.2)
        assert looks["same"]["inView"], f"The box went out of view: {looks}"
        assert looks["same"]["dark"], "The page was not asked for in dark"
        seen.append(looks["same"]["height"])
    assert seen[1] > seen[0] == seen[2], f"The page did not follow the card's size: {seen}"


def check_after_tick(helper, app, card):
    """What follows a tick: the next site's box, then the first site's next try, in full view."""
    server = helper.server
    server.box["same"].clear()
    server.reload["same"].set()
    app.until("the next site's turn", lambda: len(on_screen(helper) - {card}) == 1)
    next_card, = on_screen(helper) - {card}
    app.until("the first site is gone", lambda: on_screen(helper) == {next_card}, 1)
    app.until("the next card's place", lambda: area_of(next_card) == app.card_area(), 1)
    server.ready["second"].set()
    answered(helper, app, "second")

    # Its viewer was asked already, so the next try does not wait for a box out of sight.
    app.until("the second try", lambda: on_screen(helper) == {card})
    assert not server.box["same"].is_set()
    server.ready["same"].set()
    app.until("no card at the end", lambda: not on_screen(helper))
    answered(helper, app, "same")


def check_strict_site(helper, app):
    """A box that appeared out of sight is not the one the viewer gets: the page starts once more
    where they see it. A site that refuses the answers is not asked for ever."""
    server, name = helper.server, "strict"
    began = server.began[name]
    server.box[name].set()
    ask(helper, name, STRICT)
    card = shown_card(helper, app)
    app.until("the page starts again on the card", lambda: len(began) == 2, 3)
    app.pump(0.5)
    first, second = began
    assert first[1] > USER32.GetSystemMetrics(79), f"The first page was not out of sight: {first}"
    place_of_card = area_of(card)[:2]
    assert all(abs(one - other) <= 2 for one, other in zip(second, place_of_card)), (second, place_of_card)
    assert on_screen(helper) == {card}, "The card did not stay for the page"

    server.reload[name].set()  # what a refused answer looks like: a new challenge page
    app.until("one more try after the first refusal", lambda: len(began) == 3)
    app.until("its card", lambda: on_screen(helper) == {card}, 2)
    app.pump(0.3)
    server.reload[name].set()
    app.until("the end of the check", (helper.folder / f"result-{name}.txt").is_file, 3)
    assert "ok=false" in helper.result(name), helper.result(name)
    assert "does not accept" in helper.result(name), helper.result(name)
    app.until("no card at the end", lambda: not on_screen(helper), 1)
    app.pump(0.3)
    assert len(began) <= 4, f"The site was asked again: {began}"
    refusals = [line for line in helper.logs if "did not accept the answer" in line and STRICT in line]
    assert len(refusals) == 2, refusals
    for fact in ("refused=1", "status=403", "new_pass=Some(false)", "after_tick=Some("):
        assert fact in refusals[0], (fact, refusals)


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
        server.box, server.reload, server.looks = defaultdict(Event), defaultdict(Event), {}
        server.began = defaultdict(list)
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
                speed = check_unseen(helper, app)
                card, waited = check_card(helper, app)
                check_place(helper, app, card)
                check_looks(helper, app)
                check_after_tick(helper, app, card)
                check_strict_site(helper, app)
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
    frames = ", ".join(str(one["frames"]) for one in speed.values())
    print(f"Checks nobody has to see: never on screen; {frames} frames in {MEASURE_SECS} s")
    print("A site that refuses answers: started in view, asked twice, then left alone")
    print(f"Check card: passed; on screen {waited * 1000:.0f} ms after the box")


if __name__ == "__main__":
    main()
