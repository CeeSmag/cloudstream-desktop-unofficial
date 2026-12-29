"""Stand-in sites on this PC for trying out scripts/check_lab.py. Nothing here contacts a real site.

Each site is a name under .localhost and behaves in one way: it lets the browser in by itself, after a press
on its box, never, or only when its page did not notice something a version of the helper does. What a page
and its server can notice is kept in `StandIn.facts`.
"""

import json
from collections import defaultdict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Lock, Thread

HOST = "127.0.0.1"
SECRET = "SECRET"
# What Cloudflare asks browsers to tell about themselves, and the one hint that dark pages could change.
HINTS = ("Sec-CH-UA-Bitness, Sec-CH-UA-Arch, Sec-CH-UA-Full-Version, Sec-CH-UA-Mobile, Sec-CH-UA-Model, "
         "Sec-CH-UA-Platform-Version, Sec-CH-UA-Full-Version-List, Sec-CH-UA-Platform, Sec-CH-UA, UA-Bitness, "
         "UA-Arch, UA-Full-Version, UA-Mobile, UA-Model, UA-Platform-Version, UA-Platform, UA, "
         "Sec-CH-Prefers-Color-Scheme")

# The box is low on the page, so that the helper's script has to scroll to it. The page says at its first script
# and again when the box is pressed what it knows of itself.
CHALLENGE = """<!doctype html><title>One moment</title><body style="margin: 0; height: 2000px"><script>
const known = () => ({visibility: document.visibilityState, place: [screenX, screenY].map(side => side * devicePixelRatio),
    size: [innerWidth, innerHeight, outerWidth, outerHeight], focus: document.hasFocus(),
    dark: matchMedia('(prefers-color-scheme: dark)').matches, app: !!(window.chrome && window.chrome.webview)});
const first = known(), turns = [];
document.addEventListener('visibilitychange', () => turns.push(document.visibilityState));
const tell = (word, more) => fetch(`/${word}/PAGE`, {method: 'POST', keepalive: true, body: JSON.stringify(more)});
tell('began', first);
</script><h1>Stand-in site</h1><p>NAME</p>
<div id="box" style="position: absolute; left: 20px; top: 235px; width: 300px; height: 65px; background: #f6b26b">
<input type="hidden" name="cf-turnstile-response">Stand-in box</div><script>
const box = document.getElementById('box'), kind = 'KIND';
box.hidden = true;
let pressed = false;
const showBox = () => {
    box.hidden = false;
    dispatchEvent(new MessageEvent('message', {origin: 'https://challenges.cloudflare.com', data: {event: 'interactiveBegin'}}));
    setInterval(() => {
        const {left, top, bottom} = box.getBoundingClientRect();
        if (!pressed) tell('box', {...known(), turns, scrolled: scrollY > 0, spot: [left + 30, (top + bottom) / 2].map(side => side * devicePixelRatio)});
    }, 250);
};
if (kind === 'itself') setTimeout(() => location.reload(), 1200);
if (kind === 'box') setTimeout(showBox, 1200);
box.addEventListener('pointerdown', async (press) => {
    if (pressed || !press.isTrusted) return;
    pressed = true;
    dispatchEvent(new MessageEvent('message', {origin: 'https://challenges.cloudflare.com', data: {event: 'interactiveEnd'}}));
    await tell('pressed', {...known(), turns, scrolled: scrollY > 0});
    setTimeout(() => location.reload(), 300);
});
</script>"""


class StandIn(BaseHTTPRequestHandler):
    """One request to a stand-in site. The server keeps what was told, by the site's name."""

    def do_GET(self):
        name = self.headers["Host"].partition(".")[0]
        if self.path.partition("?")[0] != "/":
            return self.reply("", 404)
        server = self.server
        with server.lock:
            server.requests[name].append(list(self.headers.items()))
            page = len(server.requests[name])
        if name.startswith("open"):
            return self.reply("<title>The site</title>")
        if name.startswith("moved"):
            port = server.server_port
            return self.reply("", 302, [("Location", f"http://open-{name}.localhost:{port}/?token={SECRET}")])
        if name.startswith("blocked"):
            return self.reply("<title>Access denied</title>", 403)
        if server.lets_in(name, self.headers.get("Cookie", "")):
            return self.reply("<title>The site</title>", cookie=f"{SECRET}-{name}-in")
        kind = "itself" if name.startswith("itself") else "nothing" if name.startswith("nobox") else "box"
        body = CHALLENGE.replace("PAGE", str(page)).replace("NAME", name).replace("KIND", kind)
        self.reply(body, 403, [("cf-mitigated", "challenge"), ("Accept-CH", HINTS), ("Critical-CH", "Sec-CH-UA-Bitness"),
                               ("CF-RAY", "8f1a2b3c4d5e6f70-AMS")])

    def do_POST(self):
        name = self.headers["Host"].partition(".")[0]
        said = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        word, _, page = self.path.strip("/").partition("/")
        with self.server.lock:
            self.server.told[name].append((word, int(page), said))
        # An answer brings a new pass, whether the site then takes it or not.
        cookie = f"{SECRET}-{name}-{page}" if word == "pressed" else None
        self.reply("", cookie=cookie)

    def reply(self, body, status=200, headers=(), cookie=None):
        self.send_response(status)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        for header, value in headers:
            self.send_header(header, value)
        if cookie:
            self.send_header("Set-Cookie", f"cf_clearance={cookie}; Path=/; Max-Age=864000; HttpOnly")
        self.end_headers()
        try:
            self.wfile.write(body.encode())
        except (BrokenPipeError, ConnectionResetError):
            pass  # a helper that ends lets go of its pages

    def log_message(self, *args):
        pass


class StandInServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self):
        super().__init__((HOST, 0), StandIn)
        self.lock = Lock()
        self.requests, self.told = defaultdict(list), defaultdict(list)
        self.screens = (0, 0, 0, 0)
        self.gives = set()  # sites that hand out a pass at once
        Thread(target=self.serve_forever, daemon=True).start()

    def forget(self, name):
        """The next helper meets the site for the first time."""
        with self.lock:
            self.requests.pop(name, None)
            self.told.pop(name, None)

    def words(self, name, word):
        with self.lock:
            return [(page, said) for told, page, said in self.told[name] if told == word]

    def lets_in(self, name, cookies):
        if name.startswith("itself"):
            return bool(self.words(name, "began"))
        if name in self.gives:
            return True
        if name.startswith("knows") and SECRET in dict(self.requests[name][0]).get("Cookie", ""):
            return False  # it was here before with this browser
        presses = self.words(name, "pressed")
        if not presses or name.startswith("refuses"):
            return False
        if not name.startswith("minds"):
            return True
        page, press = presses[-1]
        return not any(self.noticed(name, press).get(word) for word in name.split("-")[1:])

    def noticed(self, name, press):
        """What the pages of a site could notice of the helper: the words of `minds-<word>`."""
        left, top, right, bottom = self.screens
        starts = [said for _, said in self.words(name, "began")]
        unseen = any(not (left <= said["place"][0] < right and top <= said["place"][1] < bottom) for said in starts)
        return {
            "script": press["scrolled"],
            "dark": press["dark"],
            "place": unseen,
            "birth": all(said["visibility"] == "visible" for said in starts),
        }
