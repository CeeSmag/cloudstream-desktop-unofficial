"""Check what the detailed log tells of site checks (Windows only).

Run with python scripts/check_verify_log.py path/to/cloudstream-verify [--out folder].
Local pages only: it never contacts a real site. The helper starts with the ordinary log and gets the
detailed one while it runs. Every address, cookie and answer the pages use is marked as a secret, and
none may reach the log. All of it is told from outside the page: what the widget says in it is not heard.
--out writes the lines of each check into a file of its own, to read them.
"""

import argparse
import ctypes
import subprocess
import tempfile
from collections import defaultdict
from http.server import ThreadingHTTPServer
from pathlib import Path

from check_verify_card import (
    PAGE_SECS, STILL_SECS, USER32, AppWindow, MeasuredPage, on_screen, place, press_box, serve, shown_card, told,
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
            body = f"""<script data-own src="/cdn-cgi/lost.js?token={SECRET}-ADDRESS"></script><script>
                for (const data of [{{event: 'init'}}, {{event: 'complete', token: '{SECRET}-ANSWER'}}, {{event: 'fail', code: '600010'}}])
                    dispatchEvent(new MessageEvent('message', {{origin: 'https://challenges.cloudflare.com', data}}));
                </script>{body}"""
        elif kind == "challenge":
            body, status = "<title>The site</title>", 200
            pairs = [("Set-Cookie", f"cf_clearance={SECRET}-{name}-in; Path=/; Max-Age=864000; HttpOnly")]
        elif kind == "told" and body == "anew":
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


def runs(helper, app, name, page=1):
    app.until(f"page {page} of {name}", lambda: len(helper.server.began[name]) == page)
    app.pump(0.5)


def on_the_card(helper, app, name, page=1):
    """The page number `page` of `name` runs on the card."""
    runs(helper, app, name, page)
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
    """The page goes on without the viewer, as many do, and is never seen."""
    ask(helper, "itself", "one.localhost")
    runs(helper, app, "itself")
    assert not on_screen(helper), "The page is on a screen"
    helper.server.ready["itself"].set()
    over(helper, app, "itself")
    return tell(helper, "itself", (
        "began; passes in the browser: none", "asked for: the check begins",
        "reference 8f1a2b3c4d5e6f70, data centre AMS; asked for with: none",
        "the page starts visible out of the viewer's sight", "loads itself; nobody had pressed in it",
        "answered: 200 the site itself", "ended: passed",
    ))


def after_a_press(helper, app):
    """The usual course: a page that brings a pass by itself, then the one with the box. The pass from the check
    before is there from the start and known as an old one."""
    ask(helper, "pressed", "one.localhost")
    runs(helper, app, "pressed")
    helper.server.anew["pressed"].set()
    card = on_the_card(helper, app, "pressed", 2)
    press_box(helper, app, card, "pressed")
    helper.server.lets_in.add("pressed")
    helper.server.anew["pressed"].set()
    over(helper, app, "pressed")
    return tell(helper, "pressed", (
        "began; passes in the browser: pass 1 (from before)", "asked for with: pass 1 (from before)",
        "the page starts visible out of the viewer's sight", "pass 2 (new) came", "asked for with: pass 2 (new)",
        "from now on for the viewer: the site asks once more after a new pass",
        "the page starts visible on the card", "the viewer pressed in the page",
        "loads itself after a press", "asked for with: pass 3 (new)", "ended: passed",
    ))


def refused(helper, app):
    """A viewer who wants to see the check, and three answers that bring a pass the site does not take, with a page
    between them that loads itself anew and brings one as well."""
    server = helper.server
    ask(helper, "refused", "two.localhost")
    runs(helper, app, "refused")
    helper.send("show", "two.localhost", "refused")
    for page, is_pressed in enumerate((True, False, True, True), 1):
        card = on_the_card(helper, app, "refused", page)
        if is_pressed:
            press_box(helper, app, card, "refused")
        server.anew["refused"].set()
    over(helper, app, "refused")
    return tell(helper, "refused", (
        "a file of the site's check did not load (Script): status 500",
        "from now on for the viewer: the viewer wants to see it", "the page is now visible on the card",
        "the viewer pressed in the page",
        "data centre FRA (the page before came from AMS: the connection has changed); asked for with: pass 1 (new)",
        "did not accept the answer, although a new pass had come of it; refusals so far: 1",
        "loads itself; nobody had pressed in it", "asked for with: pass 2 (new)", "the viewer pressed in the page",
        "refusals so far: 2", "the viewer pressed in the page", "refusals so far: 3", "ended: refused",
    ))


def loaded_again(helper, app):
    """Nothing happens in the page, so it comes onto the card, and then the viewer has it loaded again."""
    server, name = helper.server, "still"
    ask(helper, name, "three.localhost")
    app.until("the offer", lambda: told(helper, "stands-still", name), PAGE_SECS + STILL_SECS + 3)
    assert len(server.asked[name]) == 1, "The page was loaded without the viewer"
    helper.send("load-again", name)
    on_the_card(helper, app, name, 2)
    server.ready[name].set()
    over(helper, app, name)
    return tell(helper, name, (
        "from now on for the viewer: its page does not go on by itself", "the page is now visible on the card",
        "nothing happens in the page; the viewer may load it again",
        "asked for: the viewer wants it loaded again", "ended: passed",
    ))


def skipped(helper, app):
    ask(helper, "skipped", "four.localhost")
    runs(helper, app, "skipped")
    helper.send("cancel", "skipped")
    over(helper, app, "skipped")
    return tell(helper, "skipped", ("the page starts visible out of the viewer's sight", "ended: not passed, verification was cancelled"))


def run(helper, app):
    place(helper, app)
    without_details(helper, app, "quiet")
    helper.send("log", "1")
    stories = {check.__name__: check(helper, app) for check in (by_itself, after_a_press, refused, loaded_again, skipped)}
    assert any("setup of the verification helper" in line for line in helper.logs), "No line tells the build"
    helper.send("log", "0")
    app.pump(0.3)
    told_before = len(helper.logs)
    ask(helper, "silent", "silent.localhost")
    app.until("its page", lambda: helper.server.began["silent"])
    helper.server.ready["silent"].set()
    over(helper, app, "silent")
    assert not [line for line in helper.logs[told_before:] if " DEBUG " in line], "The switch is not followed"
    assert not [line for line in helper.logs if "widget reports" in line or "600010" in line], "The page is listened to"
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
        server.passes, server.lets_in = defaultdict(int), set()
        serve(server)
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
