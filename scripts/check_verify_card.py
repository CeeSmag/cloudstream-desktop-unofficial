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
STRICT, PRESSED, ALONE = "strict.localhost", "pressed.localhost", "alone.localhost"
WIDGET = "widget.localhost"
MEASURE_SECS = 3
ANSWER_SECS = 10  # `ANSWER_TIME` in crates/cloudflare_bridge
STANDSTILL_SECS = 12  # `STANDSTILL` in crates/cloudflare_window


class MeasuredPage(Page):
    """The challenge page of the window checks, which also reports how fast the browser runs it.

    Its box is far down the page, in a frame of another site, and wants a click with the words of
    Cloudflare's widget.
    """

    def do_GET(self):
        kind, _, name = self.path.strip("/").partition("/")
        if kind == "frame":
            return self.html(f"""<body style="background: teal"><script>addEventListener('pointerdown',
                (press) => fetch('/pressed/{name}', {{method: 'POST', body: press.isTrusted}}))</script>""")
        if kind == "challenge" and (answer := self.server.slow.get(name)):
            answer.wait(30)
        if kind != "told":
            return super().do_GET()
        for word in ("reload", "anew"):
            if getattr(self.server, word)[name].is_set():
                getattr(self.server, word)[name].clear()
                return self.html(word)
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
            body = f"""<script>const bornAs = document.visibilityState;</script>{body}<h1>Card fixture {mode}</h1>
            <div id="box" style="margin: 300vh 0; height: 65px; background: orange">
            <input type="hidden" name="cf-turnstile-response">
            <iframe src="http://{WIDGET}:{self.server.server_port}/frame/{mode}"
            style="width: 300px; height: 65px; border: 0"></iframe></div><script>
            fetch('/began/{mode}', {{method: 'POST', body: JSON.stringify(
                {{place: [screenX, screenY].map(side => side * devicePixelRatio), bornAs}})}});
            let frames = 0; const started = performance.now();
            (function count() {{ frames++; requestAnimationFrame(count); }})();
            setTimeout(() => fetch('/speed/{mode}', {{method: 'POST', body: JSON.stringify(
                {{frames, visibility: document.visibilityState}})}}), {MEASURE_SECS * 1000});
            const widgetSays = (event) => window.dispatchEvent(new MessageEvent('message', {{
                origin: 'https://challenges.cloudflare.com', data: {{event}}}}));
            let told = false;
            setInterval(async () => {{
                const word = await (await fetch('/told/{mode}')).text();
                if (word === 'reload') widgetSays('interactiveEnd');
                if (word === 'reload' || word === 'anew') location.reload();
                if (word === 'box' && !told) {{
                    told = true;
                    widgetSays('interactiveBegin');
                }}
                if (told) {{
                    const {{left, top, bottom}} = document.getElementById('box').getBoundingClientRect();
                    fetch('/looks/{mode}', {{method: 'POST', body: JSON.stringify(
                        {{visibility: document.visibilityState, inView: top >= 0 && bottom <= innerHeight, height: innerHeight,
                        place: [screenX, screenY].map(side => side * devicePixelRatio),
                        box: [screenX + left + 40, screenY + (top + bottom) / 2].map(side => side * devicePixelRatio),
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


def on_card(app, place):
    return all(abs(one - other) <= 2 for one, other in zip(place, app.card_area()))


def check_after_tick(helper, app, card):
    """The card stays with the site that was just ticked until its answer is known: first it asks once more,
    then it never answers, and only then the next site has its turn."""
    server = helper.server
    pages, others = server.began["same"], server.began["second"]
    before, waiting = len(pages), len(others)
    for name in ("same", "second"):
        server.slow[name] = Event()
    server.box["same"].clear()
    server.reload["same"].set()
    app.until("the page is gone", lambda: not on_screen(helper), 1)
    app.pump(1.5)
    assert not told(helper, "shown", "second"), "The card went to the next site"
    assert not on_screen(helper), "A window without a page covers the app's card"
    server.slow.pop("same").set()
    app.until("the site asks once more", lambda: len(pages) == before + 1)
    app.until("its card", lambda: on_screen(helper) == {card}, 1)
    assert on_card(app, pages[-1]["place"]), ("The page did not start on the card", pages[-1], app.card_area())
    app.pump(0.3)
    assert len(pages) == before + 1, "The page started twice"

    # A site that never answers does not keep the others waiting for ever.
    server.slow["same"] = Event()
    ticked = time.monotonic()
    server.box["same"].set()
    server.reload["same"].set()
    app.until("the next site's turn", lambda: told(helper, "shown", "second"), ANSWER_SECS + 3)
    waited = time.monotonic() - ticked
    assert waited > ANSWER_SECS - 1, f"The card waited only {waited:.1f} s for the answer"
    server.slow.pop("second").set()
    app.until("the next site's page", lambda: len(others) == waiting + 1)
    app.until("the next site's card", lambda: len(on_screen(helper)) == 1 and card not in on_screen(helper), 1)
    assert on_card(app, others[-1]["place"]), others[-1]
    server.ready["second"].set()
    answered(helper, app, "second")

    # The answer comes after all, out of sight. The viewer was asked already, so they see its page start.
    app.until("no card", lambda: not on_screen(helper), 2)
    before = len(pages)
    server.box["same"].clear()
    server.slow.pop("same").set()
    app.until("the second try", lambda: on_screen(helper) == {card})
    app.until("its page", lambda: len(pages) > before)
    app.pump(0.3)
    assert on_card(app, pages[-1]["place"]), pages[-1]
    server.ready["same"].set()
    app.until("no card at the end", lambda: not on_screen(helper))
    answered(helper, app, "same")


def check_closed_card(helper, app):
    """A video opens and the card closes while a page is on its way to it and two more sites wait. When it opens
    again every page starts once where the viewer sees it, when its turn comes."""
    server, names = helper.server, ("early", "later", "last")
    for name in names:
        ask(helper, name, f"{name}.localhost")
        app.until(f"the page of {name}", lambda: len(server.began[name]) == 1)
    server.slow["early"] = Event()
    server.box["early"].set()
    app.until("the card", lambda: told(helper, "shown", "early"))
    for name in names[1:]:
        server.box[name].set()
        check_rests(helper, app, name, True)
    place(helper, app, visible=False)
    app.pump(0.2)
    server.slow.pop("early").set()
    check_rests(helper, app, "early", True)
    assert not on_screen(helper), "The card is closed"
    starts = {name: len(server.began[name]) for name in names}
    assert starts == {"early": 2, "later": 1, "last": 1}, starts

    place(helper, app)
    for name in names:
        app.until(f"{name} on the card", lambda: len(server.began[name]) > starts[name])
        app.pump(0.6)
        assert len(server.began[name]) == starts[name] + 1, f"{name} started several times"
        assert on_card(app, server.began[name][-1]["place"]), server.began[name][-1]
        assert len(on_screen(helper)) == 1, "Not one check on the card"
        server.ready[name].set()
        answered(helper, app, name)
    app.until("no card at the end", lambda: not on_screen(helper))


def check_empty_page(helper, app):
    """A page on the card that never shows its box is loaded again by itself, twice, and then the check ends."""
    server, name = helper.server, "empty"
    ask(helper, name, f"{name}.localhost")
    app.until("the page out of sight", lambda: len(server.began[name]) == 1)
    server.slow[name] = Event()
    server.box[name].set()
    app.until("the card", lambda: told(helper, "shown", name))
    server.box[name].clear()
    server.slow.pop(name).set()
    times = []
    for page in (2, 3, 4):
        app.until(f"page {page}", lambda: len(server.began[name]) == page, STANDSTILL_SECS + 3)
        times.append(time.monotonic())
        assert on_card(app, server.began[name][-1]["place"]), server.began[name][-1]
    app.until("the end of the check", (helper.folder / f"result-{name}.txt").is_file, STANDSTILL_SECS + 3)
    times.append(time.monotonic())
    waits = [later - sooner for sooner, later in zip(times, times[1:])]
    assert all(abs(wait - STANDSTILL_SECS) < 1.5 for wait in waits), waits
    assert "did not get any further" in helper.result(name) and "retry=true" in helper.result(name), helper.result(name)
    app.until("no card at the end", lambda: not on_screen(helper), 1)
    app.pump(0.3)
    assert len(server.began[name]) == 4, "The page was loaded after the end"


def press_box(helper, app, card, name):
    """The viewer's press in the box's frame, handed to the browser's own window: the mouse of whoever uses
    this PC stays where it is, and so does their keyboard."""
    server, browser = helper.server, []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def find(window, _):
        kind = ctypes.create_unicode_buffer(64)
        USER32.GetClassNameW(window, kind, len(kind))
        if kind.value == "Chrome_RenderWidgetHostHWND":
            browser.append(window)
        return True

    USER32.EnumChildWindows(card, find, 0)
    server.looks.pop(name, None)
    app.until("the box in view", lambda: server.looks.get(name, {}).get("inView"), 2)
    spot = wintypes.POINT(*(round(side) for side in server.looks[name]["box"]))
    USER32.ScreenToClient(browser[0], ctypes.byref(spot))
    server.pressed.pop(name, None)
    for message, buttons in ((0x0200, 0), (0x0201, 1), (0x0202, 0)):  # move, down, up
        USER32.PostMessageW(browser[0], message, buttons, spot.y << 16 | spot.x)
    app.until("the press in the frame", lambda: server.pressed.get(name), 2)
    app.pump(0.2)


def check_presence(helper, app, name, host, presses):
    """The page loads itself anew after each of `presses`, with a press in the box's frame before or with nobody
    there. No tick is ever reported. Returns what the log says of each."""
    server = helper.server

    def lines():
        return [line for line in helper.logs if host in line and "after_press=" in line]

    server.box[name].set()
    ask(helper, name, host)
    # The first page appears out of sight and starts once more on the card.
    for page, is_pressed in enumerate(presses, 2):
        card = shown_card(helper, app)
        app.until("the page on the card", lambda: len(server.began[name]) == page)
        app.pump(0.3)
        if is_pressed:
            press_box(helper, app, card, name)
        server.anew[name].set()
        app.until("a line in the log", lambda: len(lines()) == page - 1)
    for line, is_pressed in zip(lines(), presses):
        words = ("did not accept", "after_press=Some(") if is_pressed else ("no answer was heard of", "after_press=None")
        assert all(word in line for word in ("after_tick=None", *words)), line
    return lines()


def check_viewer_signs(helper, app):
    """A press in the box's frame is an answer, also where the box reports no tick. Pages that load themselves
    anew with nobody there say nothing about answers, before a press or after it."""
    lines = check_presence(helper, app, "pressed", PRESSED, (False, True, False, True))
    assert [f"refused={count}" in line for count, line in zip((0, 1, 1, 2), lines)] == [True] * 4, lines
    app.until("the end of the check", (helper.folder / "result-pressed.txt").is_file, 3)
    assert "does not accept" in helper.result("pressed"), helper.result("pressed")
    app.until("no card at the end", lambda: not on_screen(helper), 2)

    check_presence(helper, app, "alone", ALONE, (False,) * 4)
    app.pump(0.5)
    assert not (helper.folder / "result-alone.txt").exists(), helper.result("alone")
    helper.send("cancel", "alone")
    app.until("no card at the end", lambda: not on_screen(helper), 2)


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
    first, second = (page["place"] for page in began)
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


def check_starts(server):
    """No page finds itself hidden when its first script runs, wherever and however often it was started."""
    pages = [(name, page["bornAs"]) for name, pages in server.began.items() for page in pages]
    hidden = [name for name, born_as in pages if born_as != "visible"]
    assert not hidden, f"{len(hidden)} of {len(pages)} pages started hidden: {hidden}"
    return len(pages)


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
        server.box, server.reload, server.anew = defaultdict(Event), defaultdict(Event), defaultdict(Event)
        server.looks, server.pressed, server.slow = {}, {}, {}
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
                check_closed_card(helper, app)
                check_strict_site(helper, app)
                check_viewer_signs(helper, app)
                check_empty_page(helper, app)
                pages = check_starts(server)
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
    print(f"All {pages} pages were visible from their first script")
    print("The card stays with a ticked site until it answers; a card that opens again starts its page once")
    print("A page on the card without its box is loaded again twice, then the check ends")
    print("A site that refuses answers: started in view, asked twice, then left alone")
    print("Only a tick or a press in the box counts as an answer; pages that load anew with nobody there do not")
    print(f"Check card: passed; on screen {waited * 1000:.0f} ms after the box")


if __name__ == "__main__":
    main()
