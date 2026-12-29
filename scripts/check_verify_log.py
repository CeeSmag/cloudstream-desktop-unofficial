"""Check what the detailed log tells of site checks (Windows only).

Run with python scripts/check_verify_log.py path/to/cloudstream-verify [--out folder].
Local pages only: it never contacts a real site. The helper starts with the ordinary log and gets the
detailed one while it runs. Every address, cookie and answer the pages use is marked as a secret, and
none may reach the log. --out writes the lines of each check into a file of its own, to read them.
"""

import argparse
import ctypes
import subprocess
import tempfile
from collections import defaultdict
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Event, Thread

from check_verify_card import (
    STANDSTILL_SECS, USER32, AppWindow, MeasuredPage, on_screen, place, press_box, shown_card, told,
)
from check_verify_window import HOST, Helper

SECRET = "SECRET"


class ToldPage(MeasuredPage):
    """A challenge page with what a real one has besides: files that do not load, a widget that talks, passes
    that come with an answer, and Cloudflare's reference."""

    def do_GET(self):
        self.path = self.path.partition(f"?token={SECRET}")[0]
        kind, _, name = self.path.partition("?")[0].strip("/").partition("/")
        if kind == "cdn-cgi":
            return self.reply("", "text/javascript", 500)
        if kind == "challenge" and name in self.server.lets_in:
            return self.challenge(f"/challenge/{name}", True)
        return super().do_GET()

    def html(self, body, status=200, headers=None):
        kind, _, name = self.path.partition("?")[0].strip("/").partition("/")
        pairs = list(headers.items() if isinstance(headers, dict) else headers or ())
        if kind == "challenge" and status == 403:
            centre = "FRA" if name == "refused" and self.server.passes[name] else "AMS"
            pairs.append(("CF-RAY", f"8f1a2b3c4d5e6f70-{centre}"))
            body = f"""<script src="/cdn-cgi/lost.js?token={SECRET}-ADDRESS"></script><script>
                for (const data of [{{event: 'init'}}, {{event: '{SECRET}-EVENT'}},
                    {{event: 'complete', token: '{SECRET}-ANSWER'}}, {{event: 'fail', code: '600010'}},
                    {{event: 'fail', code: '{SECRET}-CODE'}}])
                    dispatchEvent(new MessageEvent('message', {{origin: 'https://challenges.cloudflare.com', data}}));
                </script>{body}"""
        elif kind == "challenge":
            body, status = "<title>The site</title>", 200
            pairs = [("Set-Cookie", f"cf_clearance={SECRET}-{name}-in; Path=/; Max-Age=864000; HttpOnly")]
        elif kind == "told" and body == "reload":
            self.server.passes[name] += 1
            value = f"{SECRET}-{name}-{self.server.passes[name]}"
            pairs.append(("Set-Cookie", f"cf_clearance={value}; Path=/; Max-Age=864000; HttpOnly"))
        super().html(body, status, pairs)


def lines_of(helper, name):
    return [line.rstrip() for line in helper.logs if f"id={name} " in f"{line.rstrip()} "]


def ask(helper, name, host):
    url = f"http://{host}:{helper.server.server_port}/challenge/{name}?token={SECRET}-URL"
    helper.send("verify", name, host, url, "GET", "0")


def over(helper, app, name, seconds=5):
    app.until(f"the end of {name}", (helper.folder / f"result-{name}.txt").is_file, seconds)
    app.pump(0.3)


def on_the_card(helper, app, name):
    """The box of `name` appears, so its page starts again on the card and shows its box there."""
    helper.server.box[name].set()
    app.until(f"{name} on the card", lambda: told(helper, "shown", name))
    app.until("the page on the card", lambda: len(helper.server.began[name]) == 2)
    app.pump(0.5)
    return shown_card(helper, app)


def tell(helper, name, parts):
    """The lines of the check `name`, which hold `parts` in this order."""
    lines, rest = lines_of(helper, name), iter(lines_of(helper, name))
    for part in parts:
        assert any(part in line for line in rest), f"{part!r} is missing or in the wrong place:\n" + "\n".join(lines)
    story = [line for line in lines if "check: " in line]
    assert "check: ended: " in story[-1], story[-1]
    return story


def without_details(helper, app, name):
    ask(helper, name, f"{name}.localhost")
    app.until(f"the page of {name}", lambda: helper.server.began[name])
    helper.server.ready[name].set()
    over(helper, app, name)
    assert not lines_of(helper, name), lines_of(helper, name)
    assert not [line for line in helper.logs if " DEBUG " in line], "The ordinary log tells details"


def by_itself(helper, app):
    ask(helper, "itself", "one.localhost")
    app.until("its page", lambda: helper.server.began["itself"])
    app.pump(0.5)
    helper.server.ready["itself"].set()
    over(helper, app, "itself")
    return tell(helper, "itself", (
        "began; passes in the browser: none", "asked for: the check begins",
        "reference 8f1a2b3c4d5e6f70, data centre AMS; asked for with: none",
        "the page starts visible out of the viewer's sight", "loads itself; nobody had answered it",
        "answered: 200 the site itself", "ended: passed",
    ))


def after_a_tick(helper, app):
    ask(helper, "ticked", "one.localhost")
    card = on_the_card(helper, app, "ticked")
    press_box(helper, app, card, "ticked")
    helper.server.lets_in.add("ticked")
    helper.server.reload["ticked"].set()
    over(helper, app, "ticked")
    return tell(helper, "ticked", (
        "began; passes in the browser: pass 1 (from before)", "asked for with: pass 1 (from before)",
        "its box waits for a tick", "it starts again where the viewer sees it",
        "the page starts visible on the card", "its box waits for a tick", "the viewer pressed in the page",
        "the viewer ticked the box", "loads itself after the viewer's answer",
        "asked for with: pass 2 (new)", "ended: passed",
    ))


def refused(helper, app):
    ask(helper, "refused", "two.localhost")
    card = on_the_card(helper, app, "refused")
    for page in (3, 4):
        press_box(helper, app, card, "refused")
        helper.server.reload["refused"].set()
        if page == 3:
            app.until("one more try", lambda: len(helper.server.began["refused"]) == page)
            app.pump(0.5)
    over(helper, app, "refused")
    return tell(helper, "refused", (
        "the widget reports: init", "the widget reports: fail 600010",
        "a file of the site's check did not load (Script): status 500", "the viewer ticked the box",
        "data centre FRA (the page before came from AMS: the connection has changed); asked for with: pass 1 (new)",
        "did not accept the answer, although the browser holds a new pass; refusals so far: 1",
        "asked for with: pass 2 (new)", "refusals so far: 2", "ended: refused",
    ))


def without_a_box(helper, app):
    server, name = helper.server, "empty"
    server.box[name].set()
    ask(helper, name, "three.localhost")
    app.until("the card", lambda: told(helper, "shown", name))
    server.box[name].clear()
    over(helper, app, name, 3 * STANDSTILL_SECS + 8)
    return tell(helper, name, (
        "loaded again, time 1", "loaded again, time 2", "ended: no box, ",
    ))


def skipped(helper, app):
    ask(helper, "skipped", "four.localhost")
    on_the_card(helper, app, "skipped")
    helper.send("cancel", "skipped")
    over(helper, app, "skipped")
    return tell(helper, "skipped", ("its box waits for a tick", "ended: not passed, verification was cancelled"))


def run(helper, app):
    place(helper, app)
    without_details(helper, app, "quiet")
    helper.send("log", "1")
    stories = {check.__name__: check(helper, app) for check in (by_itself, after_a_tick, refused, without_a_box, skipped)}
    assert any("setup of the verification helper" in line for line in helper.logs), "No line tells the build"
    helper.send("log", "0")
    app.pump(0.3)
    told_before = len(helper.logs)
    ask(helper, "silent", "silent.localhost")
    app.until("its page", lambda: helper.server.began["silent"])
    helper.server.ready["silent"].set()
    over(helper, app, "silent")
    assert not [line for line in helper.logs[told_before:] if " DEBUG " in line], "The switch is not followed"
    leaks = [line for line in helper.logs if SECRET in line]
    assert not leaks, f"Secrets in the log: {leaks[:3]}"
    assert not on_screen(helper)
    return stories


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper", type=Path)
    parser.add_argument("--out", type=Path, help="a folder for the lines of each check")
    args = parser.parse_args()
    USER32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    app = AppWindow()
    with (
        ThreadingHTTPServer((HOST, 0), ToldPage) as server,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary,
    ):
        server.ready, server.exposed, server.speed = defaultdict(Event), Event(), {}
        server.box, server.reload, server.anew = defaultdict(Event), defaultdict(Event), defaultdict(Event)
        server.looks, server.pressed, server.slow = {}, {}, {}
        server.began, server.passes, server.lets_in = defaultdict(list), defaultdict(int), set()
        Thread(target=server.serve_forever, daemon=True).start()
        folder = Path(temporary)
        command = [
            args.helper.resolve(), "--exchange", folder, "--profile", folder / "profile",
            "--resolve-profiles", folder / "resolve_profiles",
        ]
        with subprocess.Popen(
            command, cwd=folder, creationflags=subprocess.CREATE_NO_WINDOW, text=True,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8",
        ) as proc:
            helper = Helper(proc, folder, server)
            try:
                stories = run(helper, app)
            except Exception:
                print("".join(helper.logs))
                raise
            finally:
                proc.stdin.close()
                try:
                    proc.wait(10)
                except subprocess.TimeoutExpired:
                    proc.kill()
        server.shutdown()
    app.tk.destroy()
    for name, lines in stories.items():
        print(f"{name}: {len(lines)} lines; {lines[-1].partition('check: ')[2]}")
        if args.out:
            args.out.mkdir(parents=True, exist_ok=True)
            (args.out / f"{name}.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("Detailed log of site checks: passed; no secret in it, and nothing of it while it is off")


if __name__ == "__main__":
    main()
