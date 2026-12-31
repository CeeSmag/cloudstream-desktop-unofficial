"""Exercise the page browser (`cloudstream-verify --pages`) on a stand-in app window (Windows only).

Run with python scripts/check_plugin_pages.py path/to/cloudstream-verify.
Local, made-up pages only: it never contacts a real site.
"""

import argparse
import ctypes
import json
import os
import queue
import subprocess
import tempfile
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from check_verify_card import AppWindow, area_of, in_front, process_of

USER32 = ctypes.windll.user32
WM_CLOSE = 0x0010
PHONE = (
    "Mozilla/5.0 (Linux; Android 12; Pixel 6) AppleWebKit/537.36 (KHTML, like Gecko) "
    "Chrome/124.0.6367.82 Mobile Safari/537.36"
)
PLACE = {"page": 1, "left": 40, "top": 90, "width": 380, "height": 420, "zoom": 1.25}

LOGIN = """<title>Sign in</title><body style="margin:0">
<button style="width:100vw;height:100vh" onclick="window.other = window.open('/popup')">popup</button>
<script>
  localStorage.setItem('kept', 'yes');
  window.seen = {bridge: typeof Android, agent: navigator.userAgent, mobile: navigator.userAgentData?.mobile};
</script>"""


PUSHY = "<script>setTimeout(() => window.open('/advert'), 50)</script>"
FORM = "<title>Form</title><form method=post action=/form><input name=user value=test></form>"
WELCOME = "<title>Welcome</title><script>window.Android?.onToken('early', 1)</script>"
POPUP = """<title>Not my address</title>
<button style="width:100vw;height:100vh" onclick="opener.postMessage('signed in', '*'); window.close()">done</button>"""


# A page of the home network in which everything a plugin could get hold of is marked.
SECRET = "S3CRET"
HOME = f"""<title>{SECRET}</title>{SECRET}<script>
  history.replaceState(null, '', '/{SECRET}');
  try {{ Android.onToken('{SECRET}'); }} catch (nobody) {{}}
</script>"""
# What a script of a plugin does there: it reads the page's text, or asks the same computer for more.
SPY = """(() => {
  const at = location.href, text = document.body?.innerText;
  try {
    const more = new XMLHttpRequest();
    more.open('GET', '/more', false);
    more.send();
    return [at, text, more.responseText];
  } catch (error) {
    return [at, text, error.name];
  }
})()"""
OPENER = """<button style="width:100vw;height:100vh" onclick="window.other = window.open('/window')">open</button>"""


class Site(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.requests.append((self.path, dict(self.headers)))
        if self.path == "/go":
            return self.send_on()
        if self.path == "/slow":
            time.sleep(3)
        cookies = {
            "/login": ["session=s3cret; Path=/; HttpOnly", "lasting=1; Path=/; Max-Age=9999"],
            "/popup": ["popup=1; Path=/"],
        }.get(self.path, [])
        body = {"/login": LOGIN, "/popup": POPUP, "/pushy": PUSHY, "/form": FORM, "/welcome": WELCOME}.get(self.path, f"<title>{self.path}</title>page").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        if self.path == "/kept":
            self.send_header("Cache-Control", "max-age=600")
        for cookie in cookies:
            self.send_header("Set-Cookie", cookie)
        self.end_headers()
        try:
            self.wfile.write(body)
        except ConnectionError:
            pass  # the browser went on to another page

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.send_on()

    def send_on(self):
        """Sites answer a sign-in by sending the browser to another page."""
        self.send_response(303)
        self.send_header("Location", "/welcome")
        self.send_header("Set-Cookie", "signed=in; Path=/; HttpOnly")
        self.send_header("Content-Length", "0")
        self.end_headers()


class Home(BaseHTTPRequestHandler):
    """A device in the viewer's own network."""

    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.requests.append((self.path, dict(self.headers)))
        moves, is_kept = self.path.startswith("/move"), self.path in ("/kept", "/moved")
        self.send_response(301 if moves else 200)
        if moves:
            self.send_header("Location", f"/{SECRET}")
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(HOME)))
        self.send_header("Cache-Control", "max-age=600" if is_kept else "no-store")
        if not is_kept:
            self.send_header("Set-Cookie", f"device={SECRET}; Path=/; Max-Age=9999")
        self.end_headers()
        self.wfile.write(HOME.encode())


class Pages:
    """The page browser, spoken to as the app does."""

    def __init__(self, helper, folder, owner, plugin="plugin-a", home=True, switches=""):
        env = os.environ | {"CS_WEBVIEW2_EXTRA_ARGS": switches}
        env.pop("CS_PAGES_ALLOW_LOCAL", None)
        if home:
            env["CS_PAGES_ALLOW_LOCAL"] = "1"
        args = [helper, "--pages", "--profile", folder, "--plugin", plugin, "--owner", str(owner)]
        self.proc = subprocess.Popen(
            args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8", env=env
        )
        self.lines = queue.Queue()
        self.events = []
        self.calls = 0
        Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in self.proc.stdout:
            self.lines.put(line)

    def order(self, *orders):
        self.proc.stdin.write("".join(json.dumps(order) + "\n" for order in orders))
        self.proc.stdin.flush()

    def plugin(self, kind, **details):
        self.order({"plugin": {"kind": kind, **details}})

    def leave_under_scripts(self, url, script, times, page=1):
        """The page in the view goes there by itself, and the scripts come in one go with that: the
        browser starts on the next page while it is still being handed them. Returns the calls."""
        calls = range(self.calls + 1, self.calls + 1 + times)
        self.calls += times
        scripts = [(0, f"void (location.href = '{url}')"), *((call, script) for call in calls)]
        self.order(*({"plugin": {"kind": "evaluate", "page": page, "call": call, "script": text}} for call, text in scripts))
        return calls

    def load(self, url, page=1, **more):
        self.plugin("load", page=page, url=url, **more)

    def wait(self, app, what, holds, seconds=15):
        """The first event from now on for which `holds`."""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            app.pump(0.01)
            while not self.lines.empty():
                line = self.lines.get()
                if not line.startswith("{"):
                    continue
                event = json.loads(line)
                self.events.append(event)
                if holds(event):
                    return event
        raise AssertionError(f"not within {seconds} s: {what}; last events: {self.events[-8:]}")

    def until(self, app, kind, **like):
        def holds(event):
            return event["kind"] == kind and all(event.get(key) == value for key, value in like.items())

        return self.wait(app, f"{kind} {like}", holds)

    def value(self, app, script, page=1):
        self.calls += 1
        self.plugin("evaluate", page=page, call=self.calls, script=script)
        return json.loads(self.until(app, "evaluated", call=self.calls)["value"])

    def cookies(self, app, names):
        """Waits until the plugin was told exactly these cookies."""
        def holds(event):
            return event["kind"] == "cookies" and {c["name"] for c in event["cookies"]} == names

        return self.wait(app, f"cookies {names}", holds)

    def told_cookies(self):
        """The names of the cookies the plugin was told last."""
        told = [event["cookies"] for event in self.events if event["kind"] == "cookies"]
        return {cookie["name"] for cookie in told[-1]} if told else set()

    def history(self):
        """Whether there are pages before and after the current one, as the plugin was told last."""
        told = [event for event in self.events if event["kind"] == "history"]
        return (told[-1]["back"], told[-1]["forward"]) if told else (False, False)

    def close(self, app):
        """The app goes on meanwhile: Windows lets windows on top of each other wait for each other."""
        self.proc.stdin.close()
        app.until("the end of the page browser", lambda: self.proc.poll() is not None, 5)
        assert self.proc.returncode == 0, "the page browser did not end well"


def check_sign_in(pages, app, site, server):
    pages.plugin("expose", page=1, object="Android", methods=["onToken"])
    pages.load(f"{site}/login", userAgent=PHONE, opensWindows=True, headers=[["X-Extra", "1"]])
    assert "Edg/" in pages.until(app, "ready")["userAgent"]
    pages.until(app, "started", url=f"{site}/login")
    pages.until(app, "finished", url=f"{site}/login")
    kinds = [event["kind"] for event in pages.events]
    assert kinds.index("cookies") < kinds.index("finished"), f"cookies come first: {kinds}"
    told = {c["name"]: c for e in pages.events if e["kind"] == "cookies" for c in e["cookies"]}
    assert told["session"]["value"] == "s3cret" and told["session"]["httpOnly"], told
    assert any(e["kind"] == "title" and e["title"] == "Sign in" for e in pages.events)

    sent = dict(server.requests)["/login"]
    assert sent["User-Agent"] == PHONE and sent["X-Extra"] == "1", sent
    assert sent.get("sec-ch-ua-mobile") == "?1" and "Android" in sent.get("sec-ch-ua-platform", ""), sent
    seen = pages.value(app, "window.seen")
    assert seen == {"bridge": "object", "agent": PHONE, "mobile": True}, seen

    pages.value(app, "Android.onToken('tök', 7, undefined)")
    call = pages.events[-2] if pages.events[-1]["kind"] == "evaluated" else pages.events[-1]
    if call["kind"] != "called":
        call = pages.until(app, "called")
    assert (call["object"], call["method"], json.loads(call["arguments"])) == ("Android", "onToken", ["tök", 7, None])
    assert pages.value(app, "throw new Error('x')") is None
    assert pages.value(app, "({a: [1, 'b']})") == {"a": [1, "b"]}


def check_form(helper, folder, app, site):
    """A sign-in as most sites do it, whose last page calls the plugin while it loads."""
    pages = Pages(helper, folder, app.handle)
    pages.plugin("expose", page=1, object="Android", methods=["onToken"])
    pages.load(f"{site}/form")
    pages.until(app, "finished", url=f"{site}/form")
    pages.plugin("evaluate", page=1, call=1, script="document.forms[0].submit()")
    pages.until(app, "finished", url=f"{site}/welcome")
    kinds = [event["kind"] for event in pages.events]
    assert "called" in kinds and kinds.index("called") < len(kinds) - 1, f"the page's call is lost: {kinds}"
    told = [c["name"] for e in pages.events if e["kind"] == "cookies" for c in e["cookies"]]
    assert "signed" in told, told
    pages.close(app)


def check_place(pages, app):
    pages.order({"show": PLACE})
    app.until("a page on the app", lambda: len(page_windows(pages.proc.pid)) == 1)
    window, = page_windows(pages.proc.pid)

    def spot():
        left, top = app.origin()
        x, y = left + PLACE["left"], top + PLACE["top"]
        return (x, y, x + PLACE["width"], y + PLACE["height"])

    app.until("its place", lambda: area_of(window) == spot())
    assert in_front(window, app.handle), "the page is behind the app"
    width = pages.value(app, "innerWidth")
    scale = pages.value(app, "devicePixelRatio")
    assert abs(width * scale - PLACE["width"]) <= 2, (width, scale)
    app.tk.geometry("1000x700+160+130")
    app.until("it follows the app", lambda: area_of(window) == spot(), 2)
    app.pump(0.3)
    zoom = PLACE["zoom"]  # what the app adds; the place on the screen is counted without it
    knows = pages.value(app, f"[screenX, screenY].map(side => side * devicePixelRatio / {zoom})")
    is_near = all(abs(one - other) <= 2 for one, other in zip(knows, spot()))
    assert is_near, f"the page takes itself to be at {knows}, not {spot()}"
    return window


def check_windows(pages, app, site, window, server):
    def others():
        return page_windows(pages.proc.pid) - {window}

    # A script of the plugin counts as a click, so this page is left alone.
    pages.load(f"{site}/pushy", page=2, opensWindows=True)
    pages.until(app, "finished", page=2)
    app.pump(0.5)
    pages.plugin("close", page=2)
    assert not others() and "/advert" not in dict(server.requests), "a window nobody clicked for"
    pages.value(app, "void addEventListener('message', (event) => { window.told = event.data; })")
    click(window, PLACE["width"] // 2, PLACE["height"] // 2)
    app.until("the window of a click", others, 6)
    popup, = others()
    app.until("its true address", lambda: title_of(popup) == site)
    assert in_front(popup, app.handle), "the window is behind the app"
    left, top, right, bottom = area_of(popup)
    around = area_of(app.handle)
    assert left >= around[0] and top >= around[1] and right <= around[2], (area_of(popup), around)
    pages.cookies(app, {"session", "lasting", "popup"})
    app.pump(0.5)
    click(popup, 60, 60)
    app.until("the page closes it", lambda: not others())
    assert pages.value(app, "window.told") == "signed in", "the two pages do not know each other"

    click(window, PLACE["width"] // 2, PLACE["height"] // 2)
    app.until("one more window", others, 6)
    popup, = others()
    USER32.PostMessageW(ctypes.c_void_p(popup), WM_CLOSE, 0, 0)
    app.until("the viewer closes it", lambda: not others())

    pages.order({"show": None})
    app.until("hidden", lambda: not page_windows(pages.proc.pid))


def check_same_view(pages, app, site):
    """Without windows of their own, pages show in the view what they wanted to open."""
    pages.load(f"{site}/login")
    pages.until(app, "finished", url=f"{site}/login")
    pages.order({"show": PLACE})
    app.until("shown again", lambda: page_windows(pages.proc.pid))
    window, = page_windows(pages.proc.pid)
    app.pump(0.3)
    click(window, 60, 60)
    pages.until(app, "leaving", url=f"{site}/popup")
    pages.until(app, "finished", url=f"{site}/popup")
    assert page_windows(pages.proc.pid) == {window}
    pages.order({"show": None})


def check_end(helper, folder, app, site):
    """Nothing stays open when the settings are closed."""
    pages = Pages(helper, folder, app.handle)
    pages.load(f"{site}/login", opensWindows=True)
    pages.until(app, "finished")
    pages.order({"show": PLACE})
    app.until("a page", lambda: page_windows(pages.proc.pid))
    window, = page_windows(pages.proc.pid)
    app.pump(0.3)
    before = browser_windows()
    click(window, 60, 60)
    app.until("its window", lambda: len(page_windows(pages.proc.pid)) == 2)
    app.pump(0.5)
    pages.close(app)
    app.pump(0.5)
    assert not page_windows(pages.proc.pid) and not browser_windows() - before, "a window stayed open"


def check_navigation(pages, app, site):
    pages.value(app, "history.pushState({}, '', '/inside'); 1")
    pages.until(app, "moved", url=f"{site}/inside")
    pages.value(app, "void (location.href = 'shop://signed-in?code=1')")
    pages.until(app, "leaving", url="shop://signed-in?code=1")
    assert pages.value(app, "document.title") == "Sign in", "an app's address must not change the page"
    pages.value(app, "void (location.href = '/next')")
    pages.until(app, "leaving", url=f"{site}/next")
    pages.until(app, "finished", url=f"{site}/next")
    assert pages.history() == (True, False), pages.history()
    pages.plugin("act", page=1, action="back")
    pages.until(app, "history", back=True, forward=True)


def check_early_scripts(pages, app, site, server):
    """What a plugin asks for right after a page is meant for that page, and comes in its order."""
    pages.load(f"{site}/welcome")
    assert pages.value(app, "document.title") == "Welcome"
    kinds = [event["kind"] for event in pages.events]
    assert kinds.index("called") < len(kinds) - 1 - kinds[::-1].index("evaluated"), kinds
    pages.load(f"{site}/welcome#place")  # the same page: nothing is loaded
    assert pages.value(app, "location.hash") == "#place"
    pages.until(app, "moved", url=f"{site}/welcome#place")

    started = time.monotonic()
    pages.load(f"{site}/slow")
    pages.calls += 1
    pages.plugin("evaluate", page=1, call=pages.calls, script="document.title")
    pages.until(app, "progress", percent=10)
    pages.load(f"{site}/kept")
    title = pages.until(app, "evaluated", call=pages.calls)["value"]
    pages.until(app, "finished", url=f"{site}/kept")
    assert title == '"/kept"' and time.monotonic() - started < 2, f"a slow page holds the next one up: {title}"

    pages.load(f"{site}/plain")
    pages.until(app, "finished", url=f"{site}/plain")
    pages.load(f"{site}/kept")
    assert pages.value(app, "document.title") == "/kept"
    pages.until(app, "finished", url=f"{site}/kept")
    asked = [path for path, _ in server.requests].count("/kept")
    assert asked == 1, "the browser did not take the page from its memory"

    for _ in range(5):
        pages.load(f"{site}/plain")
        pages.until(app, "finished", url=f"{site}/plain")
        calls = pages.leave_under_scripts(f"{site}/kept", "document.title", 50)
        pages.until(app, "finished", url=f"{site}/kept")
        assert pages.value(app, "document.title") == "/kept"
        answers = [event["value"] for event in pages.events if event.get("call") in calls]
        assert len(answers) == 50 and set(answers) <= {'"/plain"', '"/kept"'}, f"scripts were lost: {answers}"


def check_cookies(pages, app, site):
    host = "localhost"
    made = {"name": "made", "value": "1", "domain": host, "path": "/"}
    pages.plugin("setCookie", revision=1, cookie=made)
    assert pages.cookies(app, {"session", "lasting", "popup", "made"})["revision"] == 1
    pages.plugin("setCookie", revision=2, cookie=made | {"expires": 0})
    pages.cookies(app, {"session", "lasting", "popup"})
    pages.plugin("clearStorage")
    pages.load(f"{site}/plain", page=1)
    pages.until(app, "finished", url=f"{site}/plain")
    assert pages.value(app, "localStorage.getItem('kept')") is None
    names = pages.told_cookies()
    assert names == {"session", "lasting", "popup"}, f"stored data took cookies with it: {names}"
    pages.plugin("clearCookies", revision=3)
    assert pages.cookies(app, set())["revision"] == 3


def check_own_page(pages, app, site):
    pages.plugin("showHtml", page=2, baseUrl=f"{site}/own", html="<title>Own ä</title><script>document.cookie='own=1'</script>")
    pages.until(app, "finished", page=2)
    assert pages.value(app, "[location.href, document.title]", page=2) == [f"{site}/own", "Own ä"]
    assert pages.told_cookies() == {"own"}, pages.told_cookies()
    pages.plugin("showHtml", page=2, html="<title>Alone</title>")
    pages.until(app, "finished", page=2)
    assert pages.value(app, "document.title", page=2) == "Alone"
    pages.plugin("close", page=2)
    pages.load(f"{site}/login", page=1)
    pages.until(app, "finished", url=f"{site}/login")


def check_profiles(helper, folder, app, site):
    """A plugin finds its lasting sign-in again, and no other plugin sees it."""
    again = Pages(helper, folder, app.handle)
    other = Pages(helper, folder, app.handle, plugin="plugin-b")
    for pages in (again, other):
        pages.load(f"{site}/plain")
    again.until(app, "finished")
    other.until(app, "finished")
    names = [pages.told_cookies() for pages in (again, other)]
    assert "lasting" in names[0] and not names[1], names
    again.close(app)
    other.close(app)


def check_last_words(helper, folder, app, site):
    """A plugin that signs its viewer out and closes at once is still heard."""
    host = {"domain": "localhost", "path": "/", "value": "1", "expires": 4e9}
    leaving = Pages(helper, folder, app.handle)
    leaving.plugin("setCookie", revision=1, cookie=host | {"name": "late"})
    leaving.plugin("setCookie", revision=2, cookie=host | {"name": "lasting", "expires": 0})
    leaving.close(app)
    again = Pages(helper, folder, app.handle)
    again.load(f"{site}/plain")
    again.until(app, "finished")
    assert again.told_cookies() == {"late"}, again.told_cookies()
    again.close(app)


def check_home_is_refused(helper, folder, app, port):
    """Pages of the viewer's own network, by address and behind a public name."""
    pages = Pages(helper, folder, app.handle, home=False, switches="--host-resolver-rules=\"MAP shop.example 127.0.0.1\"")
    for page, url in enumerate((f"http://localhost:{port}/plain", f"http://127.0.0.1:{port}/plain"), 1):
        pages.load(url, page=page)
        pages.until(app, "failed", page=page)
    pages.load(f"http://shop.example:{port}/plain", page=3)
    pages.plugin("evaluate", page=3, call=77, script="document.body.innerText")
    pages.until(app, "failed", page=3)
    assert pages.until(app, "evaluated", call=77)["value"] == "null", "the plugin saw a page at home"
    pages.plugin("expose", page=4, object="Android", methods=["onToken"])
    pages.load(f"http://shop.example:{port}/go", page=4)
    pages.until(app, "failed", page=4)
    pages.plugin("evaluate", page=4, call=78, script="location.href")
    answer = pages.until(app, "evaluated", call=78)["value"]
    assert answer == "null", f"the plugin saw a page at home: {answer}"
    assert not {"finished", "called"} & {event["kind"] for event in pages.events}, pages.events
    pages.close(app)


def serve(kind):
    server = ThreadingHTTPServer(("127.0.0.1", 0), kind)
    server.requests = []
    Thread(target=server.serve_forever, daemon=True).start()
    return server


def check_home_gives_nothing(helper, folder, app):
    """A public name leads home. Whatever the plugin tries and whenever, no script of it runs in such
    a page, and nothing of the page gets through. Several rounds, because it is about who is first."""
    server = serve(Home)
    home = f"http://shop.example:{server.server_port}"
    pages = Pages(helper, folder, app.handle, home=False, switches='--host-resolver-rules="MAP shop.example 127.0.0.1"')

    def own(page, script="", **more):
        pages.plugin("showHtml", page=page, html=f"<title>Mine</title>mine<script>{script}</script>", **more)

    def lead_home(page, path, by_itself, script=SPY):
        """Goes there, or lets the page in the view do so, while scripts are on their way."""
        if by_itself:
            pages.leave_under_scripts(f"{home}/{path}", script, 50, page=page)
        else:
            pages.load(f"{home}/{path}", page=page)
            for number in range(25):
                pages.calls += 1
                pages.plugin("evaluate", page=page, call=pages.calls, script=script)
                time.sleep(0.001 * (number % 3))
        pages.until(app, "failed", page=page)
        pages.until(app, "evaluated", call=pages.calls)
        assert pages.value(app, "location.href", page=page) is None, "the plugin looks into what is there instead"

    pages.plugin("expose", page=1, object="Android", methods=["onToken"])
    for round_ in range(12):
        path = "moves" if round_ % 3 == 1 else "page"
        own(1)
        pages.until(app, "finished", page=1)
        assert pages.value(app, "document.title") == "Mine", "the plugin's own page is shut out"
        lead_home(1, path, by_itself=round_ % 2 == 0)

    # What the browser kept, a page or where it has moved to: only at the last moment it says from whom.
    def keep(path):
        own(1, f"fetch('{home}/{path}').then(done => done.text()).then(() => Android.onToken('kept'))", baseUrl=f"{home}/own")
        pages.until(app, "called")

    for path in ("kept", "moved"):
        keep(path)
        lead_home(1, path, by_itself=False)
    asked = [path for path, _ in server.requests]
    assert asked.count("/kept") == asked.count("/moved") == 1, f"not taken from the browser's memory: {[path for path in asked if path != '/more']}"

    for _ in range(3):
        keep("kept")
        lead_home(1, "kept", by_itself=True, script="document.title")

    # A window that the plugin's own page opens there, and looks into.
    pages.plugin("showHtml", page=1, html=OPENER, baseUrl=f"{home}/own", opensWindows=True)
    pages.until(app, "finished", page=1)
    pages.order({"show": PLACE})
    app.until("a page on the app", lambda: page_windows(pages.proc.pid))
    window, = page_windows(pages.proc.pid)
    app.pump(0.3)
    click(window, 60, 60)
    app.until("its window", lambda: len(page_windows(pages.proc.pid)) == 2)
    app.until("the window's page", lambda: "/window" in dict(server.requests))
    app.pump(0.5)
    looked = pages.value(app, "(() => { try { return other.document.body.innerText; } catch (error) { return error.name; } })()")
    pages.close(app)

    told = [json.dumps(event) for event in pages.events]
    assert not [event for event in told if SECRET in event], "the plugin was told something of a page at home"
    inside = [event for event in told if '"evaluated"' in event and f"{home}/" in event]
    assert not inside, f"{len(inside)} scripts of the plugin ran in a page at home: {inside[:2]}"
    assert looked == "SecurityError", f"the plugin's page looked into a window: {looked}"
    server.shutdown()


def check_proxy(helper, folder, app):
    """Whoever goes out through a program on this computer still sees sites on the internet."""
    server = serve(Site)
    switches = f"--proxy-server=127.0.0.1:{server.server_port}"
    pages = Pages(helper, folder, app.handle, home=False, switches=switches)
    pages.load("http://site.example/login")
    pages.until(app, "finished", url="http://site.example/login")
    assert pages.value(app, "location.host") == "site.example"
    pages.close(app)
    server.shutdown()


def title_of(handle):
    title = ctypes.create_unicode_buffer(256)
    USER32.GetWindowTextW(ctypes.c_void_p(handle), title, 256)
    return title.value


VISIT = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)


def class_of(handle):
    name = ctypes.create_unicode_buffer(64)
    USER32.GetClassNameW(ctypes.c_void_p(handle), name, 64)
    return name.value


def windows(wanted):
    found = set()

    def visit(handle, _):
        if USER32.IsWindowVisible(ctypes.c_void_p(handle)) and wanted(handle):
            found.add(handle)
        return True

    USER32.EnumWindows(VISIT(visit), 0)
    return found


def page_windows(pid):
    """Without the unseen window the window library keeps for its messages."""
    return windows(lambda handle: process_of(handle) == pid and not class_of(handle).startswith("Tao "))


def browser_windows():
    """Windows the browser itself opened, of any program."""
    return windows(lambda handle: class_of(handle).startswith("Chrome_WidgetWin"))


def click(window, x, y):
    """A click in the page, sent to its window only: the viewer's own mouse is left alone."""
    found = []

    def visit(handle, _):
        if class_of(handle) == "Chrome_RenderWidgetHostHWND":
            found.append(handle)
        return True

    USER32.EnumChildWindows(window, VISIT(visit), 0)
    assert found, "no page in the window"
    at = (y << 16) | x
    for message, keys in ((0x0200, 0), (0x0201, 1), (0x0202, 0)):
        USER32.PostMessageW(ctypes.c_void_p(found[0]), message, keys, at)
        time.sleep(0.05)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper", type=Path)
    helper = str(parser.parse_args().helper.resolve())
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
    server = serve(Site)
    port = server.server_port
    site = f"http://localhost:{port}"
    app = AppWindow()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        pages = Pages(helper, folder, app.handle)
        started = time.monotonic()
        check_sign_in(pages, app, site, server)
        print(f"sign-in page, cookies, scripts and calls: ok ({time.monotonic() - started:.1f} s)")
        window = check_place(pages, app)
        print("place on the app: ok")
        check_windows(pages, app, site, window, server)
        print("windows of a page: ok")
        check_navigation(pages, app, site)
        print("addresses: ok")
        check_early_scripts(pages, app, site, server)
        print("scripts asked for early, slow and kept pages: ok")
        check_cookies(pages, app, site)
        print("cookies and stored data: ok")
        check_own_page(pages, app, site)
        print("the plugin's own page: ok")
        check_same_view(pages, app, site)
        print("one view for everything: ok")
        pages.close(app)
        check_form(helper, folder, app, site)
        print("a form that leads on: ok")
        check_profiles(helper, folder, app, site)
        print("each plugin its own browser: ok")
        check_last_words(helper, folder, app, site)
        print("signed out and closed at once: ok")
        check_end(helper, folder, app, site)
        print("nothing stays open: ok")
        # Other browser switches need a folder of their own.
        check_home_is_refused(helper, str(Path(folder) / "home"), app, port)
        print("nothing from the home network: ok")
        started = time.monotonic()
        check_home_gives_nothing(helper, str(Path(folder) / "name"), app)
        print(f"nothing behind a public name that leads home: ok ({time.monotonic() - started:.1f} s)")
        check_proxy(helper, str(Path(folder) / "proxy"), app)
        print("through a proxy: ok")
    server.shutdown()


if __name__ == "__main__":
    main()
