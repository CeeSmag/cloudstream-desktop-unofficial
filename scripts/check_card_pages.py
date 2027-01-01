"""The made-up sites of the card checks (`check_verify_card.py`, `check_verify_picture.py`): a page laid out like
Cloudflare's, which tells what it notices and what somebody else does to it."""

import json
import time
from collections import defaultdict
from threading import Event, Thread

from check_verify_window import Page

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
const known = {bornAs: document.visibilityState, hasCalls: typeof RTCPeerConnection !== 'undefined',
    place: [screenX, screenY].map(side => side * devicePixelRatio)};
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
