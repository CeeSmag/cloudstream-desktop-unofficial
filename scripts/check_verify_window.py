"""Exercise the native verification helper with an isolated HTTP origin and desktop.

Run with python scripts/check_verify_window.py path/to/cloudstream-verify.
On Linux run under X11 with xdotool and a window manager.
"""

import argparse
import base64
import json
import os
import subprocess
import tempfile
import time
from collections import defaultdict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from queue import Empty, Queue
from threading import Event, Thread
from urllib.parse import urlsplit


HOST = "127.0.0.1"
# The sites of these scripts are on this computer, which plugins' pages and requests may otherwise not
# reach (`crates/cloudflare_window/src/home_guard`). Every script that starts a helper imports this one.
ALLOW_HOME = "CS_PAGES_ALLOW_LOCAL"
os.environ[ALLOW_HOME] = "1"


class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        address = urlsplit(self.path)
        if address.path.startswith("/ready/"):
            key = address.path.removeprefix("/ready/")
            self.html("yes" if self.server.ready[key].is_set() else "no")
        elif address.path.startswith("/challenge/"):
            self.challenge(address.path, address.query == "solved=1")
        elif address.path == "/attachment":
            self.html("fixture download", headers={"Content-Disposition": "attachment; filename=fixture-download.txt"})
        elif address.path == "/moved":
            location = f"http://localhost:{self.server.server_port}/exposed"
            self.html("", 301, [("Location", location)])
        elif address.path == "/exposed":
            self.server.exposed.set()
            self.html("")
        elif address.path == "/api-refusal":
            # A site API that refuses requests without its own header, as the site (not Cloudflare) does.
            if self.headers.get("X-Fixture-Ticket") == "ok":
                self.reply('{"ok":true}', "application/json")
            else:
                self.reply('{"ok":false,"error":"forbidden"}', "application/json; charset=UTF-8", 403)
        elif address.path == "/robots.txt":
            # A site without one, whose "not found" page is an app like any other of its pages.
            self.html("<title>Not found</title><script>fetch('/not-found-ran')</script>", 404)
        elif address.path == "/not-found-ran":
            self.server.not_found_ran = True
            self.html("")
        elif address.path == "/blocked":
            self.html("<title>Access denied</title>", 403)
        elif address.path == "/resolve-page":
            self.server.resolve_headers = dict(self.headers.items())
            self.html("""<title>Resolve Fixture</title>
            <link rel="stylesheet" href="/resolve-asset/style.css">
            <img src="/resolve-asset/banner.png">
            <script>
            fetch('/resolve-subs/en.vtt').catch(() => {});
            setTimeout(() => { fetch('/resolve-stream/master.m3u8?token=ok').catch(() => {}); }, 120);
            </script>""", headers=[("Set-Cookie", "resolve_isolated=1; Path=/")])
        elif address.path == "/resolve-iso-check":
            self.server.resolve_iso_cookie = self.headers.get("Cookie", "")
            self.html("""<title>Resolve Isolation</title>
            <script>
            setTimeout(() => { fetch('/resolve-stream/master.m3u8?iso=1').catch(() => {}); }, 40);
            </script>""")
        elif address.path.startswith("/resolve-asset/"):
            self.server.resolve_blocked_hit.set()
            self.reply("", "application/octet-stream")
        elif address.path == "/resolve-subs/en.vtt":
            self.reply("WEBVTT\n", "text/vtt")
        elif address.path == "/resolve-stream/master.m3u8":
            self.reply("#EXTM3U\n", "application/vnd.apple.mpegurl")
        else:
            self.html("""<title>Just a moment</title><body style="background:#fa00fb">
            <script>
            function report() {
                if (document.visibilityState === 'visible') fetch('/exposed');
            }
            report();
            document.addEventListener('visibilitychange', report);
            </script>""")

    def challenge(self, path, solved):
        mode = path.rsplit("/", 1)[-1]
        if not solved:
            self.html(f"""<title>Verification fixture</title><script>
            const poll = setInterval(async () => {{
                if (await (await fetch('/ready/{mode}')).text() === 'yes') {{
                    clearInterval(poll);
                    location.search = '?solved=1';
                }}
            }}, 40);
            </script>""", 403, {"cf-mitigated": "challenge"})
            return
        cookie = [("Set-Cookie", f"cf_clearance={mode}; Path={path}; HttpOnly")]
        if mode in ("same", "second", "delivery", "small"):
            self.html("<title>Verified content</title>", headers=cookie)
        elif mode == "domain-nodot":
            self.html(
                "<title>Verified domain</title>",
                headers=[
                    ("Set-Cookie", "cf_clearance=dom1; Domain=sub.localhost; Path=/; Max-Age=3600; HttpOnly"),
                    ("Set-Cookie", "sess_dom=s1; Domain=sub.localhost; Path=/"),
                    ("Set-Cookie", "host_only=h1; Path=/; Max-Age=3600"),
                ],
            )
        elif mode == "domain-dot":
            self.html(
                "<title>Verified dotted domain</title>",
                headers=[
                    ("Set-Cookie", "cf_clearance=dom2; Domain=.sub2.localhost; Path=/; Max-Age=3600; HttpOnly"),
                ],
            )
        elif mode == "host-only":
            self.html(
                "<title>Verified host-only</title>",
                headers=[
                    ("Set-Cookie", "cf_clearance=ho1; Path=/; Max-Age=3600; HttpOnly"),
                ],
            )
        elif mode == "script":
            self.html(
                f"<script>location.replace('http://localhost:{self.server.server_port}/landing')</script>",
                headers=cookie,
            )
        else:
            location = f"http://localhost:{self.server.server_port}/landing"
            headers = [] if mode == "unproven" else list(cookie)
            headers.append(("Location", location))
            self.html("", 302, headers)

    def html(self, body, status=200, headers=None):
        self.reply(body, "text/html", status, headers)

    def reply(self, body, content_type, status=200, headers=None):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Cache-Control", "no-store")
        pairs = headers.items() if isinstance(headers, dict) else (headers or ())
        for name, value in pairs:
            self.send_header(name, value)
        self.end_headers()
        try:
            self.wfile.write(body.encode())
        except (BrokenPipeError, ConnectionResetError):
            pass  # The fixture expects the browser to abort unapproved responses.

    def log_message(self, *args):
        pass


def visible_windows(pid):
    if os.name != "nt":
        result = subprocess.run(
            ["xdotool", "search", "--onlyvisible", "--all", "--pid", str(pid), "--name", "^Verify "],
            capture_output=True, text=True, check=False,
        )
        return {int(window) for window in result.stdout.split()}
    import ctypes
    from ctypes import wintypes
    user32 = ctypes.windll.user32
    windows = set()

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def collect(hwnd, _):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd):
            title = ctypes.create_unicode_buffer(256)
            user32.GetWindowTextW(hwnd, title, len(title))
            if title.value.startswith(("Verify ", "Resolve ")):
                windows.add(hwnd)
        return True

    user32.EnumWindows(collect, 0)
    return windows


def close_window(handle):
    if os.name == "nt":
        import ctypes
        ctypes.windll.user32.PostMessageW(handle, 0x0010, 0, 0)  # WM_CLOSE
    else:
        subprocess.run(["xdotool", "windowactivate", "--sync", str(handle), "key", "alt+F4"], check=True, timeout=5)


def read_exchanged(path):
    """The text of a file the helper writes, or None while there is none to read. Windows refuses one that is
    there for as long as the helper's rename has it open, so whoever waits for a file has to look again."""
    try:
        return path.read_text(encoding="utf-8")
    except (FileNotFoundError, PermissionError):
        return None


def wait_for_file(path, seconds):
    deadline = time.monotonic() + seconds
    while (text := read_exchanged(path)) is None:
        assert time.monotonic() < deadline, f"No {path.name} within {seconds} s"
        time.sleep(0.02)
    return text


class Helper:
    def __init__(self, proc, folder, server, resolve_profiles=None):
        self.proc = proc
        self.folder = folder
        self.server = server
        self.resolve_profiles = resolve_profiles
        self.statuses = Queue()
        self.resolved = Queue()
        self.logs = []
        self.reader = Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        for line in self.proc.stdout:
            fields = line.rstrip().split("\t")
            if fields[0] in ("open", "passed", "failed"):
                self.statuses.put(fields)
            elif fields[0] == "resolved":
                self.resolved.put(fields)
            else:
                self.logs.append(line)

    def send(self, *fields):
        self.proc.stdin.write("\t".join(fields) + "\n")
        self.proc.stdin.flush()

    def expect(self, kind, request, timeout=10, host=HOST):
        try:
            status = self.statuses.get(timeout=timeout)
        except Empty as error:
            raise AssertionError(f"No {kind} status for {request}") from error
        assert status[:3] == [kind, host, request], status
        return status[3:]

    def start(self, request, path=None, mode="present", host=HOST):
        path = path or f"/challenge/{request}"
        self.send(mode, request, host, f"http://{host}:{self.server.server_port}{path}", "GET", "0")
        self.expect("open", request, timeout=25, host=host)

    def wait_visible(self, count=1):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            windows = visible_windows(self.proc.pid)
            if len(windows) == count:
                return windows
            time.sleep(0.02)
        raise AssertionError(f"Expected {count} visible verification windows")

    def result(self, request):
        return wait_for_file(self.folder / f"result-{request}.txt", 5)

    def browser_fetch(self, request, host, path, header, timeout=15):
        """Asks the helper for a GET in the window of `host`, the way the sidecar does, and returns the answer."""
        url = f"http://{host}:{self.server.server_port}{path}"
        pending = self.folder / f"fetch-{request}.tmp"
        pending.write_text(f"id={request}\nhost={host}\nmethod=GET\nurl={url}\nheader={header}\n")
        pending.rename(self.folder / f"fetch-{request}.txt")
        return wait_for_file(self.folder / f"fetchresult-{request}.txt", timeout)


def check_redirect(helper):
    helper.start("cross", mode="verify")
    assert not visible_windows(helper.proc.pid)
    helper.send("show", HOST, "cross")
    window, = helper.wait_visible()
    if os.name == "nt":
        import ctypes
        assert ctypes.windll.user32.GetForegroundWindow() != window, "Show activated without a grant"
    helper.server.ready["cross"].set()
    helper.expect("passed", "cross")
    helper.wait_visible(0)
    assert "cookie=cf_clearance=cross\n" in helper.result("cross")
    helper.send("show", HOST, "cross")
    assert not helper.server.exposed.is_set(), "The redirect destination was visible"


def check_other_pages(helper):
    # An unchallenged 200 HTML page completes as BrowserClear (transport=browser, no pass payload, concealed).
    helper.start("ordinary", "/landing")
    extra = helper.expect("passed", "ordinary")
    assert extra == [], f"BrowserClear must carry no pass payload: {extra}"
    assert not visible_windows(helper.proc.pid)
    ordinary = helper.result("ordinary")
    assert "ok=true\n" in ordinary and "transport=browser\n" in ordinary, ordinary

    helper.start("attachment", "/attachment")
    helper.expect("failed", "attachment")
    assert not visible_windows(helper.proc.pid)
    assert "ok=false" in helper.result("attachment")
    assert not helper.server.exposed.is_set(), "An ordinary document was visible"
    assert not (helper.folder / "fixture-download.txt").exists()


def check_cookie_scopes(helper):
    """Verify domain (leading dot), host-only, persistent expiry, and session cookies from the real engine."""
    now_ms = int(time.time() * 1000)
    cases = [
        ("domain-nodot", "www.sub.localhost", ".sub.localhost", "dom1"),
        ("domain-dot", "api.sub2.localhost", ".sub2.localhost", "dom2"),
        ("host-only", "solo.localhost", "solo.localhost", "ho1"),
    ]
    for mode, host, expected_domain, expected_value in cases:
        helper.start(mode, mode="verify", host=host)
        helper.server.ready[mode].set()
        extra = helper.expect("passed", mode, host=host)
        assert len(extra) == 1, f"expected issued pass JSON for {mode}: {extra}"
        payload = json.loads(extra[0])
        assert payload["user_agent"], payload
        by_name = {cookie["name"]: cookie for cookie in payload["cookies"]}
        clearance = by_name["cf_clearance"]
        assert clearance["domain"] == expected_domain, f"{mode}: {clearance}"
        assert clearance["value"] == expected_value, f"{mode}: {clearance}"
        assert clearance["path"] == "/", f"{mode}: {clearance}"
        assert clearance["http_only"] is True, f"{mode}: {clearance}"
        assert now_ms + 3_500_000 <= clearance["expires_ms"] <= now_ms + 3_700_000, clearance
        if mode == "domain-nodot":
            assert by_name["sess_dom"]["domain"] == ".sub.localhost", by_name["sess_dom"]
            assert "expires_ms" not in by_name["sess_dom"], by_name["sess_dom"]
            assert by_name["host_only"]["domain"] == "www.sub.localhost", by_name["host_only"]
            assert "expires_ms" in by_name["host_only"], by_name["host_only"]
        result = helper.result(mode)
        assert "ok=true\n" in result, result
        assert f"cookie=cf_clearance={expected_value}\n" in result, result
        assert "validUntil=" in result, result


def check_script_redirect(helper):
    helper.start("script")
    helper.wait_visible()
    helper.server.ready["script"].set()
    helper.expect("passed", "script")
    helper.wait_visible(0)
    assert "cookie=cf_clearance=script\n" in helper.result("script")
    assert not helper.server.exposed.is_set()


def check_terminal_order(helper):
    second_host = "second.localhost"
    helper.start("first")
    window, = helper.wait_visible()
    helper.start("second", host=second_host)
    passed_window, = helper.wait_visible(2) - {window}
    helper.server.ready["second"].set()
    helper.expect("passed", "second", host=second_host)
    assert helper.wait_visible() == {window}
    assert "cookie=cf_clearance=second\n" in helper.result("second")
    helper.send("show", second_host, "second")
    if os.name == "nt":
        # A queued close for the kept browser context must not overwrite the passed result.
        close_window(passed_window)
    close_window(window)
    assert "viewer closed" in " ".join(helper.expect("failed", "first"))
    helper.send("show", HOST, "first")
    helper.wait_visible(0)
    assert "ok=false" in helper.result("first")


def check_failed_delivery(helper):
    helper.start("delivery")
    helper.wait_visible()
    (helper.folder / "result-delivery.tmp").mkdir()
    helper.server.ready["delivery"].set()
    assert "could not be delivered" in " ".join(helper.expect("failed", "delivery"))
    helper.wait_visible(0)
    assert not (helper.folder / "result-delivery.txt").exists()


def check_unproven_redirect(helper):
    helper.start("unproven")
    helper.wait_visible()
    helper.server.ready["unproven"].set()
    assert "could not confirm" in " ".join(helper.expect("failed", "unproven"))
    helper.wait_visible(0)
    assert "ok=false" in helper.result("unproven")
    assert not helper.server.exposed.is_set()


def check_unchallenged_redirect(helper):
    helper.start("moved", "/moved")
    extra = helper.expect("passed", "moved")
    assert extra == [], f"Redirect must carry no pass payload: {extra}"
    assert not visible_windows(helper.proc.pid)
    result = helper.result("moved")
    expected = f"http://localhost:{helper.server.server_port}/exposed"
    assert "ok=true\n" in result, result
    assert "transport=redirect\n" in result, result
    assert "status=301\n" in result, result
    assert f"location={expected}\n" in result, result
    assert not helper.server.exposed.is_set(), "The redirect destination was visible"


def check_site_refusal(helper):
    # A site API's own JSON 403 (no cf-mitigated) means the browser is not gated: BrowserClear, and the
    # window's fetch then carries the plugin's own header to the API.
    host = "refusal.localhost"
    helper.start("refusal", "/api-refusal", host=host)
    extra = helper.expect("passed", "refusal", host=host)
    assert extra == [], f"BrowserClear must carry no pass payload: {extra}"
    assert not visible_windows(helper.proc.pid)
    refusal = helper.result("refusal")
    assert "ok=true\n" in refusal and "transport=browser\n" in refusal, refusal
    answer = helper.browser_fetch("refusal-fetch", host, "/api-refusal", "X-Fixture-Ticket: ok")
    assert "ok=true\n" in answer and "status=200\n" in answer, answer

    # The same status as a page may be Cloudflare's own block: never a passage.
    helper.start("blocked", "/blocked")
    assert "could not confirm" in " ".join(helper.expect("failed", "blocked"))
    assert not visible_windows(helper.proc.pid)
    assert "ok=false" in helper.result("blocked")


def check_small_page(helper):
    """A passed window soon leaves the site's heavy page and still answers fetches."""
    host = "small.localhost"
    helper.start("small", mode="verify", host=host)
    helper.server.ready["small"].set()
    helper.expect("passed", "small", host=host)
    passed = time.monotonic()
    moved = f"http://{host}:{helper.server.server_port}/robots.txt"
    while not any("moving a quiet" in line and moved in line for line in helper.logs):
        assert time.monotonic() - passed < 6, "The window stays on the site's heavy page"
        time.sleep(0.05)
    time.sleep(1)
    assert not getattr(helper.server, "not_found_ran", False), "The site's own small page runs"
    answer = helper.browser_fetch("small-fetch", host, "/api-refusal", "X-Fixture-Ticket: ok")
    assert "ok=true\n" in answer and "status=200\n" in answer, answer


def check_page_resolve(helper):
    """Verify hidden isolated WebViewResolver flow, header injection, blacklisting, and profile cleanup."""
    req_id = "res1"
    script_b64 = base64.b64encode(b"document.title").decode("ascii")
    body = (
        f"id={req_id}\n"
        f"url=http://{HOST}:{helper.server.server_port}/resolve-page\n"
        "method=GET\n"
        "referer=https://referer.example/watch\n"
        "header=X-Resolve-Custom: ticket-42\n"
        "interceptUrl=\\.m3u8\n"
        "additionalUrl=\\.vtt\n"
        f"script={script_b64}\n"
        "timeoutMs=15000\n"
    )
    tmp = helper.folder / f"resolve-{req_id}.tmp"
    tmp.write_text(body, encoding="utf-8")
    tmp.rename(helper.folder / f"resolve-{req_id}.txt")
    helper.send("resolve", req_id)

    events = []
    seq = 0
    result_path = helper.folder / f"resolveresult-{req_id}.txt"
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        assert not visible_windows(helper.proc.pid), "WebViewResolver window must stay hidden"
        event_path = helper.folder / f"resolveevent-{req_id}-{seq}.txt"
        if text := read_exchanged(event_path):
            events.append(text)
            stop = "matched=intercept\n" in text
            reply_tmp = helper.folder / f"resolvereply-{req_id}-{seq}.tmp"
            reply_tmp.write_text("action=stop\n" if stop else "action=continue\n", encoding="utf-8")
            reply_tmp.rename(helper.folder / f"resolvereply-{req_id}-{seq}.txt")
            seq += 1
            continue
        if result_path.is_file():
            break
        time.sleep(0.025)

    assert result_path.is_file(), f"No resolveresult for {req_id}; events={events}"
    status = helper.resolved.get(timeout=5)
    assert status[:3] == ["resolved", req_id, "0"], status

    result_text = wait_for_file(result_path, 5)
    assert "ok=true\n" in result_text and "gone=false\n" in result_text, result_text
    assert "userAgent=" in result_text, result_text
    assert f"url=http://{HOST}:{helper.server.server_port}/resolve-stream/master.m3u8?token=ok\n" in result_text, result_text
    assert any("matched=additional\n" in e and "/resolve-subs/en.vtt" in e for e in events), events
    assert any("matched=intercept\n" in e and "/resolve-stream/master.m3u8?token=ok" in e for e in events), events
    assert any("kind=script\n" in e for e in events), events

    lowered = {k.lower(): v for k, v in helper.server.resolve_headers.items()}
    assert lowered.get("x-resolve-custom") == "ticket-42", lowered
    assert lowered.get("referer") == "https://referer.example/watch", lowered
    assert "cf_clearance" not in lowered.get("cookie", ""), f"Pass cookie leaked into resolve: {lowered}"
    if os.name == "nt":
        assert not helper.server.resolve_blocked_hit.is_set(), "Blacklisted .png/.css hit the server"

    profile_dir = helper.resolve_profiles / req_id
    cleanup_deadline = time.monotonic() + 10
    while profile_dir.exists() and time.monotonic() < cleanup_deadline:
        time.sleep(0.05)
    assert not profile_dir.exists(), f"Throwaway resolve profile was not deleted: {profile_dir}"

    # A second resolve on the same host must never see cookies set by the first resolve or by passes.
    req2 = "res2"
    body2 = (
        f"id={req2}\n"
        f"url=http://{HOST}:{helper.server.server_port}/resolve-iso-check\n"
        "method=GET\n"
        "interceptUrl=\\.m3u8\n"
        "timeoutMs=15000\n"
    )
    tmp2 = helper.folder / f"resolve-{req2}.tmp"
    tmp2.write_text(body2, encoding="utf-8")
    tmp2.rename(helper.folder / f"resolve-{req2}.txt")
    helper.send("resolve", req2)
    res2_path = helper.folder / f"resolveresult-{req2}.txt"
    seq2 = 0
    deadline2 = time.monotonic() + 20
    while time.monotonic() < deadline2 and not res2_path.is_file():
        event_path = helper.folder / f"resolveevent-{req2}-{seq2}.txt"
        if text := read_exchanged(event_path):
            stop = "matched=intercept\n" in text
            reply_tmp = helper.folder / f"resolvereply-{req2}-{seq2}.tmp"
            reply_tmp.write_text("action=stop\n" if stop else "action=continue\n", encoding="utf-8")
            reply_tmp.rename(helper.folder / f"resolvereply-{req2}-{seq2}.txt")
            seq2 += 1
            continue
        time.sleep(0.025)
    assert res2_path.is_file(), f"No resolveresult for {req2}"
    helper.resolved.get(timeout=5)
    iso_cookie = getattr(helper.server, "resolve_iso_cookie", "")
    assert "resolve_isolated" not in iso_cookie, f"Cookie leaked between resolves: {iso_cookie!r}"
    assert "cf_clearance" not in iso_cookie, f"Pass cookie leaked into second resolve: {iso_cookie!r}"
    assert not (helper.resolve_profiles / req2).exists(), "Resolve profile dir should not exist"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper", type=Path)
    parser.add_argument("--redirect-only", action="store_true")
    args = parser.parse_args()
    with ThreadingHTTPServer((HOST, 0), Page) as server:
        server.ready = defaultdict(Event)
        server.exposed = Event()
        server.resolve_blocked_hit = Event()
        server.resolve_headers = {}
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            run_helper(args, server)
        finally:
            server.shutdown()
    print("Native verification window checks passed")


def run_helper(args, server):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        folder = Path(temporary)
        resolve_profiles = folder / "resolve_profiles"
        flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
        with subprocess.Popen(
            [
                args.helper.resolve(),
                "--exchange", folder,
                "--profile", folder / "profile",
                "--resolve-profiles", resolve_profiles,
                "--debug",
            ],
            cwd=folder, creationflags=flags, stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, text=True, encoding="utf-8",
        ) as proc:
            helper = Helper(proc, folder, server, resolve_profiles=resolve_profiles)
            try:
                check_redirect(helper)
                if not args.redirect_only:
                    check_other_pages(helper)
                    check_unchallenged_redirect(helper)
                    check_site_refusal(helper)
                    check_cookie_scopes(helper)
                    check_script_redirect(helper)
                    check_terminal_order(helper)
                    check_unproven_redirect(helper)
                    check_failed_delivery(helper)
                    check_small_page(helper)
                    check_page_resolve(helper)
            except Exception:
                print("".join(helper.logs))
                raise
            finally:
                proc.stdin.close()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    raise


if __name__ == "__main__":
    main()
