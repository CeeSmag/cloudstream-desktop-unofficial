"""Exercises the hidden pages of plugins after a site check, with local pages.

    python scripts/check_resolve_pages.py path/to/cloudstream-verify

One browser window at a time, as on a small PC: another site's page that brings nothing is open when
a check is passed, and the site's three pages are asked for at once. They must bring their video in
time, with the site's pass and nothing else, and a page that is asked for a check nobody sees must
end early. Then a helper as the app starts it: nothing a plugin asks for in these files, a hidden page
or a request in the window of a site that was passed, brings anything from the viewer's own network,
and a page that starts a call (WebRTC) gets nothing out of the browser beside the guard.
Plays the sidecar's part of the exchange files, with its patience.

With `--measure 3` (Windows) it checks nothing but measures, three times, what the site's pages cost
after its check: processor time and memory of the helper and its browser. `--wait 18` is the patience
the sidecar had before it knew when a page opens, for a helper from before.
"""

import argparse
import base64
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Event, Thread

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_verify_window import ALLOW_HOME, HOST, Helper, Page, read_exchanged  # noqa: E402

SITE = "guarded.localhost"
TICKET = "ticket-5309"
PLUGIN_TIMEOUT = 15
SIDECAR_GRACE = 3
SIDECAR_WAIT = 30
VIDEO_AFTER_MS = 1500
SECRET = "S3CRET"
# Names that lead to this computer. The public one is made up by a switch that the guard and WebView2 read.
HOME_NAMES = {"local": "router.localhost", "public": "shop.example"}
# A check's browser goes around the guard, and only WebView2 can be told of a made-up name.
CHECKED_NAMES = {name: host for name, host in HOME_NAMES.items() if name == "local" or os.name == "nt"}

# A site on the internet by its looks. The viewer's proxy, played here, answers for it; nobody asks the address.
CALLER, CALLER_ADDRESS = "caller.example", "93.184.216.34"
CALL_SECS = 4
# The page asks the servers it names who it is, then answers its own call as if the computers at home had.
CALL = """<title>Call</title><script>
(async () => {
    const said = {offered: typeof RTCPeerConnection !== 'undefined', addresses: [], error: ''};
    try {
        const call = new RTCPeerConnection({iceServers: [{urls: SERVERS}]}), other = new RTCPeerConnection();
        call.onicecandidate = event => event.candidate && said.addresses.push(event.candidate.candidate);
        call.createDataChannel('x');
        await call.setLocalDescription(await call.createOffer());
        await other.setRemoteDescription(call.localDescription);
        await other.setLocalDescription(await other.createAnswer());
        await call.setRemoteDescription(other.localDescription);
        for (const candidate of PEERS) await call.addIceCandidate({candidate, sdpMLineIndex: 0});
        await new Promise(done => setTimeout(done, WAIT));
    } catch (error) {
        said.error = String(error);
    }
    await fetch('/said', {method: 'POST', body: JSON.stringify(said)});
    fetch('/over.m3u8');
})();
</script>"""


class GuardedPage(Page):
    """A site that wants its pass, from the browser it gave it to."""

    def do_GET(self):
        kind, _, name = self.path.strip("/").partition("/")
        if kind == "watch":
            self.watch(name)
        elif kind == "idle":
            self.html("<title>Nothing here</title>")
        elif kind == "sibling":
            self.server.sibling_cookies.append(self.headers.get("Cookie", ""))
            self.html("")
        elif kind == "video":
            self.reply("#EXTM3U\n", "application/vnd.apple.mpegurl")
        elif self.path == "/challenge/guarded?solved=1":
            self.server.agent = self.headers["User-Agent"]
            self.html("<title>Passed</title>", headers=[
                ("Set-Cookie", f"cf_clearance={TICKET}; Path=/; Max-Age=3600; HttpOnly"),
                ("Set-Cookie", "account=private; Path=/; Max-Age=3600"),
            ])
        else:
            super().do_GET()

    def watch(self, name):
        cookie = self.headers.get("Cookie", "")
        self.server.watched[name] = cookie
        if TICKET not in cookie or self.headers["User-Agent"] != self.server.agent:
            self.html("<title>Just a moment</title>", 403, {"cf-mitigated": "challenge"})
            return
        sibling = f"http://api.{SITE}:{self.server.server_port}/sibling/{name}"
        self.html(f"""<title>Player</title><script>
        fetch('{sibling}', {{mode: 'no-cors', credentials: 'include'}}).catch(() => {{}});
        setTimeout(() => fetch('/video/{name}.m3u8'), {VIDEO_AFTER_MS});
        </script>""")


class Home(BaseHTTPRequestHandler):
    """A computer in the viewer's own network that tells everybody everything."""

    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.asked.append(self.path)
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        self.wfile.write(f"<title>{SECRET}</title>{SECRET}".encode())


class Caller(Page):
    """The viewer's proxy and, behind it, a site whose page starts a call to computers at home."""

    def do_CONNECT(self):
        self.send_response(200)
        self.end_headers()
        self.close_connection = False  # what comes now is for the site

    def do_GET(self):
        calls, wait = self.server.calls, str(CALL_SECS * 1000)
        page = CALL.replace("SERVERS", json.dumps(calls.servers)).replace("PEERS", json.dumps(calls.peers))
        self.html(page.replace("WAIT", wait) if self.path == "/call" else "")

    def do_POST(self):
        self.server.said.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.html("")


class CallsAtHome:
    """Computers at home that a page names as a call's server (STUN) and as its other end."""

    def __init__(self):
        self.reached, self.listeners, self.servers, self.peers = [], [], [], []
        for address in sorted({HOST, own_address()}):
            for kind, way in ((socket.SOCK_DGRAM, "udp"), (socket.SOCK_STREAM, "tcp")):
                listener = socket.socket(socket.AF_INET, kind)
                listener.bind((address, 0))
                self.listeners.append(listener)
                port = listener.getsockname()[1]
                at, kind = f"{address}:{port}", " tcptype passive" if way == "tcp" else ""
                self.servers += [f"stun:{at}"] * (way == "udp")
                self.peers.append(f"candidate:{port} 1 {way} 2113937151 {address} {port} typ host{kind}")
                Thread(target=self.listen, args=(listener, f"{way} {at}"), daemon=True).start()

    def listen(self, listener, name):
        try:
            if listener.type == socket.SOCK_STREAM:
                listener.listen()
                while listener.accept():
                    self.reached.append(name)
            while listener.recvfrom(2048):
                self.reached.append(name)
        except OSError:
            pass  # closed

    def close(self):
        for listener in self.listeners:
            listener.close()


def own_address():
    """This computer's address in the viewer's network. Sends nothing: it only asks which one would be used."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as way_out:
        try:
            way_out.connect((CALLER_ADDRESS, 9))
        except OSError:
            return HOST  # no network
        return way_out.getsockname()[0]


class Sidecar:
    """Asks for pages and waits for them as `PageResolve.kt` does."""

    def __init__(self, helper, wait=SIDECAR_WAIT):
        self.helper, self.patience = helper, wait
        self.asked, self.opened, self.sequence, self.ended = {}, {}, {}, {}

    def ask(self, name, path, extra="", clearance=()):
        folder, port = self.helper.folder, self.helper.server.server_port
        pending = folder / f"resolve-{name}.tmp"
        pending.write_text(
            f"id={name}\nurl=http://{SITE}:{port}{path}\nmethod=GET\ninterceptUrl=\\.m3u8\n"
            f"timeoutMs={PLUGIN_TIMEOUT * 1000}\n{extra}", encoding="utf-8")
        pending.rename(folder / f"resolve-{name}.txt")
        self.helper.send("resolve", name, *clearance)
        self.asked[name], self.sequence[name] = time.monotonic(), 0

    def look(self, name):
        folder, now = self.helper.folder, time.monotonic()
        if name not in self.opened and (folder / f"resolveopen-{name}.txt").is_file():
            self.opened[name] = now
        # Looked for before the events: the helper writes it after them, so none is missed.
        answer = read_exchanged(folder / f"resolveresult-{name}.txt")
        event = read_exchanged(folder / f"resolveevent-{name}-{self.sequence[name]}.txt")
        if event:
            action = "stop" if "matched=intercept\n" in event else "continue"
            reply = folder / f"resolvereply-{name}-{self.sequence[name]}.tmp"
            reply.write_text(f"action={action}\n", encoding="utf-8")
            reply.rename(reply.with_suffix(".txt"))
            self.sequence[name] += 1
        begun = self.opened.get(name)
        # The plugin's own time runs once the page is open.
        patience = PLUGIN_TIMEOUT + SIDECAR_GRACE if begun else self.patience
        if answer is not None:
            self.ended[name] = (now - self.asked[name], answer)
        elif now - (begun or self.asked[name]) > patience:
            self.ended[name] = (now - self.asked[name], "given up")
            (folder / f"resolve-{name}.txt").unlink(missing_ok=True)
            self.helper.send("cancel-resolve", name)

    def wait(self, *names):
        """What came of the pages: how long each took from its request, and its answer."""
        while missing := [name for name in names if name not in self.ended]:
            for name in missing:
                self.look(name)
            time.sleep(0.02)
        return [self.ended[name] for name in names]


def pass_site(helper):
    """The site's check is passed; its clearance alone, as the app hands it to a page."""
    helper.start("guarded", mode="verify", host=SITE)
    helper.server.ready["guarded"].set()
    issued = json.loads(helper.expect("passed", "guarded", host=SITE)[0])
    cookie = next(cookie for cookie in issued["cookies"] if cookie["name"] == "cf_clearance")
    flags = [str(int(cookie[flag])) for flag in ("secure", "http_only")]
    return [*(cookie[field] for field in ("name", "value", "domain", "path")), *flags, str(cookie["expires_ms"])]


def check_group(helper):
    """Three pages after a pass, while another one that brings nothing holds the only place."""
    sidecar, names = Sidecar(helper), ("one", "two", "three")
    sidecar.ask("idle", "/idle/page")
    clearance = pass_site(helper)
    for name in names:
        # A plugin's own idea of a browser would not fit the pass.
        extra = "userAgent=Plugin/1\nheader=User-Agent: Plugin/1\n" if name == "two" else ""
        sidecar.ask(name, f"/watch/{name}", extra, clearance)
    answers = sidecar.wait(*names)
    print("seconds from the request:", {name: round(took, 1) for name, (took, _) in zip(names, answers)})
    for name, (took, answer) in zip(names, answers):
        assert f"/video/{name}.m3u8\n" in answer, f"{name} brought no video in {took:.1f} s: {answer}"
        assert helper.server.watched[name] == f"cf_clearance={TICKET}", helper.server.watched
    sidecar.wait("idle")
    assert helper.server.sibling_cookies == ["", "", ""], "The pass left its host"


def check_home_pages(helper):
    """Pages of the viewer's own network: by address, by a name of this computer, and behind a public name."""
    port, folder = helper.server.server_port, helper.folder
    script = base64.b64encode(b"document.documentElement.innerText").decode()
    names = {"address": HOST} | HOME_NAMES
    for name, host in names.items():
        pending = folder / f"resolve-{name}.tmp"
        pending.write_text(f"id={name}\nurl=http://{host}:{port}/hidden\nmethod=GET\ninterceptUrl=\\.m3u8\n"
                           f"timeoutMs=2500\nscript={script}\n", encoding="utf-8")
        pending.rename(folder / f"resolve-{name}.txt")
        helper.send("resolve", name)
    for name in names:
        answer = folder / f"resolveresult-{name}.txt"
        end = time.monotonic() + 25
        while not answer.is_file():
            assert time.monotonic() < end, f"the page {name} has no end"
            for event in folder.glob(f"resolveevent-{name}-*.txt"):
                reply = folder / event.name.replace("resolveevent", "resolvereply")
                reply.write_text("action=continue\n", encoding="utf-8")
            time.sleep(0.02)
    encoded = (base64.b64decode(line.partition("=")[2]).decode() for event in folder.glob("resolveevent-*.txt")
               for line in event.read_text(encoding="utf-8").splitlines() if line.startswith("value="))
    assert not [said for said in encoded if SECRET in said], "a plugin read a page at home"
    assert not helper.server.asked, f"hidden pages reached a computer at home: {helper.server.asked}"


def check_call(helper):
    """A page's call (WebRTC) goes to no computer directly, and tells the page none of the viewer's addresses."""
    name, server = "call", helper.server
    pending = helper.folder / f"resolve-{name}.tmp"
    pending.write_text(f"id={name}\nurl=http://{CALLER}/call\nmethod=GET\ninterceptUrl=\\.m3u8\n"
                       f"timeoutMs={PLUGIN_TIMEOUT * 1000}\n", encoding="utf-8")
    pending.rename(helper.folder / f"resolve-{name}.txt")
    helper.send("resolve", name)
    end = time.monotonic() + PLUGIN_TIMEOUT
    while not server.said:
        assert time.monotonic() < end, "the page that calls said nothing"
        time.sleep(0.02)
    said, reached = server.said[0], sorted(set(server.calls.reached))
    assert not reached, f"a hidden page went around the guard to {reached}; it was told {said}"
    assert own_address() not in str(said["addresses"]), f"a hidden page knows the viewer's address: {said}"
    # WebKitGTK has no switch that keeps a call to the proxy, so there is none at all.
    assert os.name == "nt" or not said["offered"], f"hidden pages are offered calls: {said}"


def check_home_fetches(helper):
    """A site was let in, and its name leads home by the time a plugin asks for more."""
    port = helper.server.server_port
    for request, host in CHECKED_NAMES.items():
        helper.send("verify", request, host, f"http://{host}:{port}/check", "GET", "0")
        helper.expect("open", request, timeout=25, host=host)
        helper.expect("passed", request, timeout=25, host=host)
        answer = helper.browser_fetch(f"fetch-{request}", host, "/admin", "Accept: text/html")
        assert "ok=false" in answer and "own network" in answer, f"a plugin read a computer at home: {answer}"


def measure_group(helper, wait):
    """What the pages of a site cost once its check is passed."""
    from measure_site_checks import Tree, cycles_per_second

    per_second, tree = cycles_per_second(), Tree(helper.proc.pid)
    clearance, sidecar = pass_site(helper), Sidecar(helper, wait)
    begun, names = tree.cycles(), ("one", "two", "three")
    for name in names:
        sidecar.ask(name, f"/watch/{name}", clearance=clearance)
    answers = sidecar.wait(*names)
    videos = sum("/video/" in answer for _, answer in answers)
    print(f"videos {videos} of 3, last page after {max(took for took, _ in answers):.1f} s, "
          f"processor {(tree.cycles() - begun) / per_second:.2f} s, "
          f"peak memory {tree.peak[0]} MiB, peak commit {tree.peak[1]} MiB, {tree.peak[2]} processes")
    tree.close()


def check_refused(helper):
    """A page without a pass meets the check, which nobody can answer there."""
    sidecar = Sidecar(helper)
    sidecar.ask("bare", "/watch/bare")
    (took, answer), = sidecar.wait("bare")
    assert helper.server.watched["bare"] == "", "A page got a pass nobody gave it"
    assert took < 10, f"The challenged page stayed open for {took:.1f} s"
    assert "gone=false\n" in answer and "check" in answer, answer


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper", type=Path)
    parser.add_argument("--measure", type=int, default=0, metavar="RUNS")
    parser.add_argument("--wait", type=int, default=SIDECAR_WAIT, metavar="SECONDS")
    parser.add_argument("--windows", default="2", help="windows the helper may have open")
    options = parser.parse_args()
    with ThreadingHTTPServer((HOST, 0), GuardedPage) as server:
        server.ready, server.exposed = defaultdict(Event), Event()
        server.watched, server.sibling_cookies, server.agent = {}, [], None
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            for _ in range(options.measure):
                run_helper(options, server, lambda helper: measure_group(helper, options.wait))
            if not options.measure:
                run_helper(options, server, check)
                check_home(options)
                print("Hidden page checks passed")
        finally:
            server.shutdown()


def check(helper):
    check_group(helper)
    check_refused(helper)
    assert not any(TICKET in line for line in helper.logs), "A pass is in the log"


def check_home(options):
    """Without the permission these scripts have; only the name is made up, for the browser and the guard."""
    names = '--host-resolver-rules="MAP shop.example 127.0.0.1"'
    environment = {key: value for key, value in os.environ.items() if key != ALLOW_HOME}
    if "public" not in CHECKED_NAMES:
        print("Not checked here: a passed site whose public name leads home, which only WebView2 can be told")
    for work in (check_home_pages, check_home_fetches):
        with ThreadingHTTPServer((HOST, 0), Home) as server:
            server.asked = []
            Thread(target=server.serve_forever, daemon=True).start()
            run_helper(options, server, work, environment | {"CS_WEBVIEW2_EXTRA_ARGS": names})
            server.shutdown()
    with ThreadingHTTPServer((HOST, 0), Caller) as server:
        server.said, server.calls = [], CallsAtHome()
        Thread(target=server.serve_forever, daemon=True).start()
        switches = (f'--host-resolver-rules="MAP {CALLER} {CALLER_ADDRESS}" '
                    f"--proxy-server={HOST}:{server.server_port}")
        try:
            run_helper(options, server, check_call, environment | {"CS_WEBVIEW2_EXTRA_ARGS": switches})
        finally:
            server.calls.close()
            server.shutdown()


def run_helper(options, server, work, environment=None):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        folder = Path(temporary)
        command = [options.helper.resolve(), "--exchange", folder, "--profile", folder / "profile",
                   "--resolve-profiles", folder / "resolve_profiles", "--max-windows", options.windows, "--debug"]
        flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
        with subprocess.Popen(command, cwd=folder, env=environment, creationflags=flags, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True, encoding="utf-8") as proc:
            helper = Helper(proc, folder, server)
            try:
                work(helper)
            except Exception:
                print("".join(helper.logs))
                raise
            finally:
                proc.stdin.close()
                proc.wait(timeout=10)


if __name__ == "__main__":
    main()
