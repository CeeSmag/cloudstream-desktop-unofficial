"""Exercise the check card of the native helper on a stand-in app window (Windows only).

Run with python scripts/check_verify_card.py path/to/cloudstream-verify.
Local pages only: it never contacts a real site.

What it protects: sites refused every check whose page the app had touched, and took the same checks from
pages left alone, on the card and out of sight. So a check runs out of sight until it needs the viewer, then on the
card, one site at a time; its pages run no script of the app, are not scrolled by it, and are not loaded again by it.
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
# The usual size of the page on the card (`USUAL` in crates/ui_slint/src/check_card_layout.rs).
USUAL = 420, 400
GAP_RIGHT, GAP_BOTTOM = 24, 30
WIDGET = "widget.localhost"
MEASURE_SECS = 3
ANSWER_SECS = 10  # `ANSWER_TIME` in crates/cloudflare_bridge
STILL_SECS = 20  # `STILL_TIME` in crates/cloudflare_window
FRESH_SECS = 30  # `FRESH` in crates/cloudflare_window
PAGE_SECS = 8  # `PAGE_TIME` in crates/cloudflare_window

# The measures of Cloudflare's page in a narrow window, with the longest text it was seen to have and a site's
# name that needs two lines. The box is a frame of another site, as Cloudflare's is.
LOOK = """<style>* { box-sizing: border-box; margin: 0 } body { font: 16px/1.5rem system-ui; min-height: 100vh }
main { margin: 4rem auto; padding-left: 1.5rem } h1 { font-size: 1.5rem; line-height: 1.75rem }
h2 { font-size: 1.25rem; line-height: 1.5rem; font-weight: 500 } p { margin-bottom: 2rem }
#box { width: 300px; height: 65px; background: orange } iframe { width: 300px; height: 65px; border: 0 }
footer { height: 60vh }</style>"""
TEXT = """<main><h1>a-rather-long-name-of-a-site.with-two-lines.test</h1><h2>Performing security verification for you</h2>
<p>This website uses a security service to protect against malicious bots. This page is displayed while the website
verifies you are not a bot.</p>"""
# What the page can tell of itself, and what somebody else does to it. A script the app used to put into pages
# answered the words of Cloudflare's widget with a message to the app and scrolled the page to the box, so the page
# says them; one that is back, or any other that scrolls or writes into the page, shows here.
WATCH = """<script>
const known = {bornAs: document.visibilityState, place: [screenX, screenY].map(side => side * devicePixelRatio)};
var isFramed = false;
const touched = [], turns = [], own = document.documentElement;
addEventListener('scroll', () => touched.push('scrolled'), true);
addEventListener('visibilitychange', () => turns.push(document.visibilityState), true);
new MutationObserver((changes) => changes.forEach(({target, addedNodes, attributeName}) => {
    const strange = [...addedNodes].filter(node => !(node.dataset && 'own' in node.dataset) && document.readyState === 'complete');
    if (attributeName || strange.length) touched.push(`${target.nodeName} ${attributeName || strange[0].nodeName}`);
})).observe(own, {subtree: true, childList: true, attributes: true});
const webview = window.chrome && window.chrome.webview;
if (webview) webview.postMessage = (word) => touched.push(`said ${JSON.stringify(word)}`);
</script>"""
REPORT = """<script>
fetch('/began/PAGE', {method: 'POST', body: JSON.stringify(known)});
let frames = 0; (function count() { frames++; requestAnimationFrame(count); })();
setTimeout(() => fetch('/speed/PAGE', {method: 'POST', body: JSON.stringify({frames, turns})}), MEASURE);
for (const event of ['init', 'interactiveBegin'])
    dispatchEvent(new MessageEvent('message', {origin: 'https://challenges.cloudflare.com', data: {event}}));
setInterval(async () => {
    const {left, top, bottom} = document.getElementById('box').getBoundingClientRect();
    fetch('/looks/PAGE', {method: 'POST', body: JSON.stringify({
        visibility: document.visibilityState, inView: top >= 0 && bottom <= innerHeight, height: innerHeight, touched, isFramed,
        place: [screenX, screenY].map(side => side * devicePixelRatio),
        box: [screenX + left + 40, screenY + (top + bottom) / 2].map(side => side * devicePixelRatio),
        dark: matchMedia('(prefers-color-scheme: dark)').matches})});
    if (await (await fetch('/told/PAGE')).text() === 'anew') location.reload();
}, 40);
</script>"""


class MeasuredPage(Page):
    """The challenge page of the window checks, laid out like Cloudflare's. It tells what it notices, and loads
    itself anew when the server says so: that is how a real one goes on, whether somebody pressed in it or not."""

    def do_GET(self):
        kind, _, name = self.path.strip("/").partition("/")
        if kind == "frame":
            return self.html(f"""<body style="background: teal"><script>addEventListener('pointerdown',
                (press) => fetch('/pressed/{name}', {{method: 'POST', body: press.isTrusted}}))</script>""")
        if kind == "challenge":
            if "?" not in name:
                self.server.asked[name].append(time.monotonic())
            if answer := self.server.slow.get(name):
                answer.wait(30)
        if kind != "told":
            return super().do_GET()
        is_told = self.server.anew[name].is_set()
        self.server.anew[name].clear()
        new = self.server.brings.pop(name, None) if is_told else None
        cookie = [("Set-Cookie", f"cf_clearance={new}; Path=/challenge/{name}; HttpOnly")] if new else None
        self.html("anew" if is_told else "", headers=cookie)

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
            name = self.path.partition("?")[0].rsplit("/", 1)[-1]
            frame = f'<iframe onload="isFramed = true" src="http://{WIDGET}:{self.server.server_port}/frame/{name}"></iframe>'
            report = REPORT.replace("PAGE", name).replace("MEASURE", str(MEASURE_SECS * 1000))
            body = f'<!doctype html>{WATCH}{body}{LOOK}{TEXT}<div id="box"><input type="hidden" name="cf-turnstile-response">{frame}</div></main><footer></footer>{report}'
        super().html(body, status, headers)


class AppWindow:
    """A plain window in the place of the app's."""

    def __init__(self):
        self.tk = tkinter.Tk()
        self.tk.title("Stand-in app window")
        self.tk.geometry("1000x700+80+80")
        self.tk.configure(bg="#101729")
        self.pump(0.3)
        self.handle = USER32.GetAncestor(self.tk.winfo_id(), 2)
        scale = USER32.GetDpiForWindow(self.handle) / 96
        self.width, self.height = (round(side * scale) for side in USUAL)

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
        return (right - self.width, bottom - self.height, right, bottom)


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


def place(helper, app, visible=True, taller=0):
    fields = (int(visible), app.handle, GAP_RIGHT, GAP_BOTTOM, app.width, app.height + taller)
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
    """How often the app was told `word` of the check `name`."""
    return sum(line.rstrip().split("\t")[::2] == [word, name] for line in helper.logs)


def said_of(helper, word, name):
    """What the last such line says besides."""
    lines = [line.rstrip().split("\t") for line in helper.logs]
    return next((line[3:] for line in reversed(lines) if len(line) > 2 and line[::2][:2] == [word, name]), None)


def on_card(app, place):
    return all(abs(one - other) <= 2 for one, other in zip(place, app.card_area()))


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
    app.until("the box in view", lambda: server.looks.get(name, {}).get("inView") and server.looks[name]["isFramed"], 4)
    spot = wintypes.POINT(*(round(side) for side in server.looks[name]["box"]))
    USER32.ScreenToClient(browser[0], ctypes.byref(spot))
    server.pressed.pop(name, None)
    for message, buttons in ((0x0200, 0), (0x0201, 1), (0x0202, 0)):  # move, down, up
        USER32.PostMessageW(browser[0], message, buttons, spot.y << 16 | spot.x)
    app.until("the press in the frame", lambda: server.pressed.get(name), 2)
    app.pump(0.2)


def is_out_of_sight(place):
    """True when a page that is at `place` is on no screen."""
    left, top = USER32.GetSystemMetrics(76), USER32.GetSystemMetrics(77)
    right, bottom = left + USER32.GetSystemMetrics(78), top + USER32.GetSystemMetrics(79)
    return not (left <= place[0] < right and top <= place[1] < bottom)


def go_on(server, name, brings=None):
    """The page of `name` loads itself anew, with a new pass if it `brings` one."""
    if brings:
        server.brings[name] = brings
    server.anew[name].set()


def check_unseen(helper, app):
    """The first pages run at full speed where nobody sees them, two at once. A page that stays comes onto the card
    as it is, one site at a time, and a check that ends before that was never seen."""
    server, first = helper.server, ("same", "second")
    USER32.SetForegroundWindow(app.handle)
    app.pump(0.2)
    place(helper, app)
    started = time.monotonic()
    for name, host in (("same", HOST), ("second", "second.localhost"), ("third", "third.localhost")):
        ask(helper, name, host)
        app.until(f"{name} is asked", lambda: server.asked[name])
    app.until("both pages", lambda: all(server.began[name] for name in first), 2)
    waited = time.monotonic() - started
    while not set(first) <= server.speed.keys():
        app.pump(0.01)
        assert not on_screen(helper), "A check that needs nobody is on a screen"
        assert time.monotonic() - started < 12, "The pages do not run"
    for name in first:
        speed, page = server.speed[name], server.began[name][0]
        assert speed["frames"] > 20 * MEASURE_SECS, f"{name} is slowed down: {speed}"
        assert not speed["turns"], f"{name} was hidden in between: {speed}"
        assert is_out_of_sight(page["place"]), page
        assert (told(helper, "checking", name), told(helper, "needs-input", name)) == (1, 0), helper.logs[-5:]
    assert not server.began["third"], "Three pages run at once"

    card = shown_card(helper, app)
    stayed = time.monotonic() - started
    assert PAGE_SECS <= stayed < PAGE_SECS + 2, f"The page came onto the card after {stayed:.1f} s"
    app.until("the second one waits", lambda: told(helper, "needs-input", "second") == 1, 2)
    assert (told(helper, "shown", "same"), told(helper, "shown", "second")) == (1, 0)
    check_rests(helper, app, "second", True)
    app.until("the third one's turn", lambda: server.began["third"], 2)
    app.pump(0.5)
    server.ready["third"].set()
    answered(helper, app, "third")
    assert not told(helper, "needs-input", "third") and on_screen(helper) == {card}, "A check that needed nobody was seen"
    assert [len(server.asked[name]) for name in (*first, "third")] == [1, 1, 1], "The app loaded a page again"
    # Somebody may be using this PC, so the keyboard may move on; it must not move to a check.
    assert process_of(USER32.GetForegroundWindow()) != helper.proc.pid, "The card took the keyboard"
    return card, waited, server.speed["same"]["frames"]


def check_rests(helper, app, name, expected):
    """The page of `name` knows whether anybody sees it."""
    wanted, looks = "hidden" if expected else "visible", helper.server.looks
    app.until(f"{name} is {wanted}", lambda: looks.get(name, {}).get("visibility") == wanted, 4)


def check_card(helper, app, card):
    """The card follows the app and closes with it. The page goes on where it was: nothing loads it again."""
    app.until("the card's place", lambda: area_of(card) == app.card_area(), 1)
    assert in_front(card, app.handle), "The card is behind the app"
    assert USER32.GetWindow(card, 4) == app.handle, "The card is not owned by the app"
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
    check_rests(helper, app, "same", False)

    place(helper, app, visible=False)
    app.until("the card closed", lambda: not on_screen(helper))
    check_rests(helper, app, "same", True)
    place(helper, app)
    app.until("the card opened again", lambda: on_screen(helper) == {card})
    check_rests(helper, app, "same", False)
    assert len(helper.server.asked["same"]) == 1, "The page was loaded again"


def check_place(helper, app, card):
    """The page knows where on the screen it is, also after the app moved."""
    looks = helper.server.looks

    def knows():
        page, real = looks.get("same", {}).get("place"), area_of(card)[:2]
        return page and all(abs(one - other) <= 2 for one, other in zip(page, real))

    app.until("the page knows its place on the card", knows, 2)
    app.tk.geometry("1000x700+220+170")
    app.until("the card follows the app", lambda: area_of(card) == app.card_area(), 2)
    app.until("the page knows that it moved with the app", knows, 2)


def check_looks(helper, app):
    """The box of a page as tall as a real one is in view on the usual card, and nobody scrolled to it. The page
    follows the card's size and is a dark one."""
    looks, seen = helper.server.looks, []
    for taller in (0, 60, 0):
        place(helper, app, taller=taller)
        looks.clear()
        app.pump(0.4)
        look = looks["same"]
        assert look["inView"], f"The box is not in view: {look}"
        assert look["dark"], "The page was not asked for in dark"
        seen.append(look["height"])
    assert seen[1] > seen[0] == seen[2], f"The page did not follow the card's size: {seen}"


def check_standstill(helper, app, card):
    """A page in which nothing happens is left alone; the app only hears that it may offer to load it again. A press
    takes that back, and it is the viewer who has it loaded again. Meanwhile another check comes to need them."""
    server = helper.server
    ask(helper, "fresh", "fresh.localhost")
    app.until("a page out of sight", lambda: server.began["fresh"])
    go_on(server, "fresh", brings="new")
    app.until("the word that it needs the viewer", lambda: told(helper, "needs-input", "fresh"), 2)

    offer = lambda is_still: said_of(helper, "stands-still", "same") == [str(int(is_still))]  # noqa: E731
    app.until("the offer", lambda: offer(True), STILL_SECS + 2)
    app.pump(3)
    assert len(server.asked["same"]) == 1, "The app loaded the page again by itself"
    press_box(helper, app, card, "same")
    app.until("the offer is taken back", lambda: offer(False), 1)
    helper.send("load-again", "same")
    app.until("the page once more", lambda: len(server.began["same"]) == 2)
    assert on_card(app, server.began["same"][1]["place"]), server.began["same"]
    assert not [line for line in helper.logs if "did not accept" in line], "What the viewer asked for is no refusal"


def check_after_press(helper, app, card):
    """The card stays with the site that was just answered until its word is known: first it asks once more, then it
    never answers, and only then the next sites have their turn. One goes on where its page was; the other one's had
    not started yet and has waited so long that the site is asked for a new one."""
    server = helper.server
    pages = server.began["same"]
    before = len(pages)
    server.slow["same"] = Event()
    press_box(helper, app, card, "same")
    go_on(server, "same")
    app.until("the page is gone", lambda: not on_screen(helper), 1)
    app.until("the word that the site works on it", lambda: told(helper, "checking", "same") == 2, 1)
    app.pump(1.5)
    assert not told(helper, "shown", "second"), "The card went to the next site"
    assert not on_screen(helper), "A window without a page covers the app's card"
    server.slow.pop("same").set()
    app.until("the site asks once more", lambda: len(pages) == before + 1)
    app.until("its card", lambda: on_screen(helper) == {card}, 1)
    assert on_card(app, pages[-1]["place"]), ("The page did not start on the card", pages[-1], app.card_area())
    assert told(helper, "needs-input", "same") == 2, "The app was not told that it is the viewer's turn"

    # A site that never answers does not keep the others waiting for ever.
    app.pump(max(0, server.asked["fresh"][1] + FRESH_SECS + 1 - time.monotonic()))
    server.slow["same"] = Event()
    gone = time.monotonic()
    go_on(server, "same")
    app.until("the next site's turn", lambda: told(helper, "shown", "second"), ANSWER_SECS + 3)
    waited = time.monotonic() - gone
    assert waited > ANSWER_SECS - 1, f"The card waited only {waited:.1f} s for the answer"
    check_rests(helper, app, "second", False)
    assert len(server.asked["second"]) == 1, "The page did not go on where it was"
    server.ready["second"].set()
    answered(helper, app, "second")
    app.until("the last site's page", lambda: len(server.began["fresh"]) == 2)
    assert len(server.asked["fresh"]) == 3, "The page had waited too long and started all the same"
    assert on_card(app, server.began["fresh"][1]["place"]), server.began["fresh"]
    server.ready["fresh"].set()
    answered(helper, app, "fresh")

    # The answer comes after all.
    app.until("no card", lambda: not on_screen(helper), 2)
    before = len(pages)
    server.slow.pop("same").set()
    app.until("the card once more", lambda: on_screen(helper) == {card})
    app.until("its page", lambda: len(pages) == before + 1)
    assert on_card(app, pages[-1]["place"]), pages[-1]
    server.ready["same"].set()
    app.until("no card at the end", lambda: not on_screen(helper))
    answered(helper, app, "same")


def check_usual_course(helper, app):
    """As real sites do it: the first page loads itself anew, the second one as well with a pass, and the site asks
    all the same. Only the third page, with the box, is for the viewer, and it starts before their eyes."""
    server, name = helper.server, "usual"
    ask(helper, name, f"{name}.localhost")
    for number, brings in ((1, None), (2, "new")):
        app.until(f"page {number}", lambda: len(server.began[name]) == number)
        app.pump(1)
        assert not on_screen(helper), f"Page {number} is on a screen"
        assert is_out_of_sight(server.began[name][-1]["place"]), server.began[name]
        go_on(server, name, brings)
    app.until("the page with the box", lambda: len(server.began[name]) == 3, 3)
    assert on_card(app, server.began[name][-1]["place"]), ("It did not start on the card", server.began[name])
    assert len(server.asked[name]) == 3, "The app asked for a page"
    assert [told(helper, word, name) for word in ("checking", "needs-input", "shown")] == [1, 1, 1], helper.logs[-9:]
    press_box(helper, app, shown_card(helper, app), name)
    server.ready[name].set()
    answered(helper, app, name)
    app.until("no card at the end", lambda: not on_screen(helper))


def check_closed_card(helper, app):
    """While a video plays or a dialog is open there is no card. Checks run out of sight all the same: one ends there,
    also while the app is minimised, and the others go as far as they get without the viewer."""
    server = helper.server
    place(helper, app, visible=False)
    for name in ("alone", "stays"):
        ask(helper, name, f"{name}.localhost")
        app.until(f"{name} runs", lambda: server.began[name])
    server.ready["alone"].set()
    answered(helper, app, "alone")
    ask(helper, "course", "course.localhost")
    app.until("the next one runs", lambda: server.began["course"])
    go_on(server, "course", brings="new")
    app.until("both wait for the viewer", lambda: all(told(helper, "needs-input", name) for name in ("stays", "course")), PAGE_SECS + 2)
    check_rests(helper, app, "stays", True)
    app.tk.iconify()
    app.pump(0.3)
    ask(helper, "small", "small.localhost")
    app.until("a page while the app is minimised", lambda: server.began["small"])
    server.ready["small"].set()
    answered(helper, app, "small")
    app.tk.deiconify()
    app.pump(0.5)
    assert not on_screen(helper), "The card is closed"
    assert not [line for line in helper.logs if line.startswith("shown") and line.split("\t")[2].strip() in ("alone", "stays", "course", "small")]
    assert [len(server.began[name]) for name in ("stays", "course")] == [1, 1], "A page for the viewer started without them"

    place(helper, app)
    for name, pages in (("stays", 1), ("course", 2)):
        app.until(f"{name} on the card", lambda: told(helper, "shown", name) and len(server.began[name]) == pages)
        app.pump(0.6)
        assert len(server.asked[name]) == pages, f"{name} was loaded again"
        assert len(on_screen(helper)) == 1, "Not one check on the card"
        server.ready[name].set()
        answered(helper, app, name)
    assert on_card(app, server.began["course"][1]["place"]), server.began["course"]
    app.until("no card at the end", lambda: not on_screen(helper))


def go_through(helper, app, name, presses):
    """The viewer asks to see the check at once. Its page loads itself anew after each of `presses`, with a press in
    the box's frame before or with nobody there."""
    server, host = helper.server, f"{name}.localhost"
    ask(helper, name, host)
    app.until("the page", lambda: server.began[name])
    assert not on_screen(helper), "Nobody has asked for it yet"
    helper.send("show", host, name)
    app.until("the check they asked for", lambda: on_screen(helper), 1)
    assert len(server.asked[name]) == 1, "The page was loaded again for it"
    for page, is_pressed in enumerate(presses, 1):
        card = shown_card(helper, app)
        app.until("the page on the card", lambda: len(server.began[name]) == page)
        app.pump(0.3)
        if is_pressed:
            press_box(helper, app, card, name)
        go_on(server, name)
        app.until("the page is gone", lambda: len(server.asked[name]) == page + 1)
    app.pump(0.5)
    return [line for line in helper.logs if host in line and "did not accept the answer" in line]


def check_answers(helper, app):
    """Who presses in the two pages before the box has not used up their answers. A site that refuses three is not
    asked again. Only a page with a press in it was answered."""
    server = helper.server
    assert len(go_through(helper, app, "hasty", (True, True))) == 2
    app.until("the page with the box", lambda: len(server.began["hasty"]) == 3)
    press_box(helper, app, shown_card(helper, app), "hasty")
    server.ready["hasty"].set()
    answered(helper, app, "hasty")

    lines = go_through(helper, app, "strict", (False, True, False, True, True))
    assert len(lines) == 3, lines
    for count, line in enumerate(lines, 1):
        for fact in (f"refused={count}", "status=403", "has_new_pass=false"):
            assert fact in line, (fact, line)
    app.until("the end of the check", (helper.folder / "result-strict.txt").is_file, 3)
    assert "ok=false" in helper.result("strict") and "does not accept" in helper.result("strict"), helper.result("strict")
    app.until("no card at the end", lambda: not on_screen(helper), 2)
    assert len(server.began["strict"]) == 5, "The site was asked again"
    assert told(helper, "needs-input", "strict") == 3, "The card's words changed with every page"

    assert not go_through(helper, app, "nobody", (False,) * 5)
    assert not (helper.folder / "result-nobody.txt").exists(), helper.result("nobody")
    helper.send("cancel", "nobody")
    app.until("no card at the end", lambda: not on_screen(helper), 2)

    ask(helper, "dropped", "dropped.localhost")
    app.until("a page out of sight", lambda: server.began["dropped"])
    helper.send("cancel", "dropped")
    app.until("its end", (helper.folder / "result-dropped.txt").is_file, 3)
    app.until("its window's end", lambda: not visible_windows(helper.proc.pid), 3)


def check_pages(server):
    """Every page there was started visible, and nothing of the app's was ever noticed in one."""
    pages = [(name, page["bornAs"]) for name, pages in server.began.items() for page in pages]
    hidden = [name for name, born_as in pages if born_as != "visible"]
    assert not hidden, f"{len(hidden)} of {len(pages)} pages started hidden: {hidden}"
    touched = {name: look["touched"] for name, look in server.looks.items() if look["touched"]}
    assert not touched, f"Pages were touched: {touched}"
    return len(pages)


def serve(server):
    """What the pages say and are told."""
    server.ready, server.exposed, server.anew = defaultdict(Event), Event(), defaultdict(Event)
    server.asked, server.began = defaultdict(list), defaultdict(list)
    server.looks, server.pressed, server.slow, server.speed, server.brings = {}, {}, {}, {}, {}
    Thread(target=server.serve_forever, daemon=True).start()


def run(helper, app):
    card, waited, frames = check_unseen(helper, app)
    check_card(helper, app, card)
    check_place(helper, app, card)
    check_looks(helper, app)
    check_standstill(helper, app, card)
    check_after_press(helper, app, card)
    check_usual_course(helper, app)
    check_closed_card(helper, app)
    check_answers(helper, app)
    pages = check_pages(helper.server)
    print(f"All {pages} pages started visible from their first script; {frames} frames in {MEASURE_SECS} s out of sight")
    print(f"A page that stays, one that follows a new pass and one asked for are on the card; what ends before is never seen")
    print("No page was touched, scrolled or loaded again by the app; the box of a tall page is in view")
    print("A page in which nothing happens is offered to be loaded again, and the viewer's word loads it")
    print("The card stays with an answered site until its word is known; the next page waits for its turn")
    print("Without a card checks go as far as they get alone, also while the app is minimised")
    print("Presses in the two pages before the box cost nothing; a site that refuses three answers is left alone")
    print(f"Check card: passed; the first page was there after {waited * 1000:.0f} ms")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("helper", type=Path)
    args = parser.parse_args()
    USER32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    app = AppWindow()
    with (
        ThreadingHTTPServer((HOST, 0), MeasuredPage) as server,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary,
    ):
        serve(server)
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
                run(helper, app)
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


if __name__ == "__main__":
    main()
