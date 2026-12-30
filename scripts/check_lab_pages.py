"""Stand-in sites on this PC for trying out scripts/check_lab.py. Nothing here contacts a real site.

Each site is a name under .localhost and behaves in one way: it lets the browser in by itself, after a press
on its box, never, or only when its page did not start out of sight. `usual` ones go on like the real sites of the
viewer's tests: two pages that load themselves anew, the second with a new pass, and the box on the third.
"""

import json
from collections import defaultdict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Lock, Thread

from check_verify_card import LOOK, TEXT

HOST = "127.0.0.1"
SECRET = "SECRET"

# Laid out like Cloudflare's page (check_verify_card.py). The page says at its first script, and again while its box
# waits and when it is pressed, what it knows of itself.
CHALLENGE = """<!doctype html><title>One moment</title><script>
const known = () => ({visibility: document.visibilityState, place: [screenX, screenY].map(side => side * devicePixelRatio),
    dark: matchMedia('(prefers-color-scheme: dark)').matches, scrolled: scrollY > 0});
const tell = (word, more) => fetch(`/${word}/PAGE`, {method: 'POST', keepalive: true, body: JSON.stringify(more)});
tell('began', known());
</script>""" + LOOK + TEXT + """
<div id="box" hidden>Stand-in box</div></main><script>
const box = document.getElementById('box'), kind = 'KIND';
let pressed = false;
const showBox = () => {
    box.hidden = false;
    setInterval(() => {
        const {left, top, bottom} = box.getBoundingClientRect();
        if (!pressed) tell('box', {...known(), spot: [left + 30, (top + bottom) / 2].map(side => side * devicePixelRatio)});
    }, 250);
};
if (kind === 'itself') setTimeout(() => location.reload(), 1200);
if (kind === 'brings') setTimeout(async () => { await tell('brought', known()); location.reload(); }, 1200);
if (kind === 'box') setTimeout(showBox, 1200);
box.addEventListener('pointerdown', async (press) => {
    if (pressed || !press.isTrusted) return;
    pressed = true;
    await tell('pressed', known());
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
            server.requests[name] += 1
            page = server.requests[name]
        if name.startswith("open"):
            return self.reply("<title>The site</title>")
        if name.startswith("moved"):
            port = server.server_port
            return self.reply("", 302, [("Location", f"http://open-{name}.localhost:{port}/?token={SECRET}")])
        if name.startswith("blocked"):
            return self.reply("<title>Access denied</title>", 403)
        if server.lets_in(name):
            return self.reply("<title>The site</title>", cookie=f"{SECRET}-{name}-in")
        kind = "itself" if name.startswith("itself") else "nothing" if name.startswith("nobox") else "box"
        if name.startswith("usual"):
            kind = {1: "itself", 2: "brings"}.get(page, "box")
        body = CHALLENGE.replace("PAGE", str(page)).replace("NAME", name).replace("KIND", kind)
        self.reply(body, 403, [("cf-mitigated", "challenge"), ("CF-RAY", "8f1a2b3c4d5e6f70-AMS")])

    def do_POST(self):
        name = self.headers["Host"].partition(".")[0]
        said = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        word, _, page = self.path.strip("/").partition("/")
        with self.server.lock:
            self.server.told[name].append((word, int(page), said))
        # An answer brings a new pass, whether the site then takes it or not, and so do some pages by themselves.
        cookie = f"{SECRET}-{name}-{page}" if word in ("pressed", "brought") else None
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
        self.requests, self.told = defaultdict(int), defaultdict(list)
        self.screens = (0, 0, 0, 0)
        Thread(target=self.serve_forever, daemon=True).start()

    def forget(self, name):
        """The next helper meets the site for the first time."""
        with self.lock:
            self.requests.pop(name, None)
            self.told.pop(name, None)

    def words(self, name, word):
        with self.lock:
            return [(page, said) for told, page, said in self.told[name] if told == word]

    def lets_in(self, name):
        if name.startswith("itself"):
            return bool(self.words(name, "began"))
        if name.startswith("refuses") or not self.words(name, "pressed"):
            return False
        return not name.startswith("minds-place") or all(self.is_on_screen(said) for _, said in self.words(name, "began"))

    def is_on_screen(self, said):
        """Whether a page that `said` this of itself was somewhere the viewer could see it."""
        left, top, right, bottom = self.screens
        return left <= said["place"][0] < right and top <= said["place"][1] < bottom
