"""Exercise the check card whose page the app draws itself (Linux; counterpart of check_verify_card.py).

Run with python scripts/check_verify_picture.py path/to/cloudstream-verify, with GDK_BACKEND=x11 as well.
Local pages only: it never contacts a real site. This script takes the app's part: it gets the pictures and sends back
what a viewer does in them. It finds the box by looking at the picture, so what is pressed is what is seen.
"""

import argparse
import os
import subprocess
import tempfile
import time
from http.server import ThreadingHTTPServer
from pathlib import Path

from check_card_pages import MEASURE_SECS, PAGE_SECS, MeasuredPage, check_pages, serve
from check_verify_window import HOST, Helper

USUAL = 420, 400  # `USUAL` in crates/ui_slint/src/check_card_layout.rs
TEAL = bytes((0, 128, 128))  # the box's frame of another site


class Picture:
    """What the app shows on the card."""

    def __init__(self, page, width, height):
        self.page, self.width, self.height = page, width, height
        self.rows = [bytearray(3 * width) for _ in range(height)]

    def patch(self, left, top, width, height, rgb):
        for row in range(height):
            self.rows[top + row][3 * left:3 * (left + width)] = rgb[3 * width * row:3 * width * (row + 1)]

    def box_width(self):
        return max(row.count(TEAL) for row in self.rows)

    def box(self):
        """The middle of the box, or None while it is not in the picture."""
        found = [(row.find(TEAL * 20) // 3, y) for y, row in enumerate(self.rows) if TEAL * 20 in row]
        return (found[0][0] + 40, (found[0][1] + found[-1][1]) // 2) if found else None


class DrawnHelper(Helper):
    """A helper whose output has pictures between its lines."""

    def __init__(self, *args):
        self.picture, self.taken = None, 0
        super().__init__(*args)

    def read(self):
        while line := self.proc.stdout.readline():
            fields = line.decode().rstrip("\n").split("\t")
            if fields[0] == "picture":
                page, width, height, left, top, *size = map(int, fields[1:])
                rgb = self.proc.stdout.read(3 * size[0] * size[1] + 1)
                assert rgb[-1:] == b"\n", "The pixels do not end where they should"
                shown = self.picture
                if shown is None or (shown.page, shown.width, shown.height) != (page, width, height):
                    assert (left, top, *size) == (0, 0, width, height), f"The first picture is not whole: {fields}"
                    shown = Picture(page, width, height)
                shown.patch(left, top, *size, rgb)
                self.picture, self.taken = shown, self.taken + 1
            elif fields[0] == "picture-gone":
                self.picture = None
            else:
                self.logs.append(line.decode())

    def send(self, *fields):
        self.proc.stdin.write(("\t".join(map(str, fields)) + "\n").encode())
        self.proc.stdin.flush()

    def card(self, visible=True, scale=1, taller=0):
        width, height = (round(side * scale) for side in USUAL)
        self.send("card", int(visible), f"picture:{round(1000 * scale)}", 32, 32, width, height + taller)

    def ask(self, name):
        host = f"{name}.localhost"
        self.send("verify", name, host, f"http://{host}:{self.server.server_port}/challenge/{name}", "GET", 0)

    def told(self, word, name):
        return sum(line.rstrip().split("\t")[::2] == [word, name] for line in self.logs)

    def press(self, page, x, y):
        for action in ("move", "press", "release"):
            self.send("input", page, action, x, y)

    def press_box(self, name):
        until("the box in the picture", lambda: self.picture and self.picture.box(), 4)
        self.server.pressed.pop(name, None)
        self.press(self.picture.page, *self.picture.box())
        until("the press in the frame", lambda: self.server.pressed.get(name) is True, 2)

    def answered(self, name):
        until(f"the answer for {name}", (self.folder / f"result-{name}.txt").is_file)
        assert f"cookie=cf_clearance={name}\n" in self.result(name)


def until(what, holds, seconds=12):
    end = time.monotonic() + seconds
    while not holds():
        assert time.monotonic() < end, f"Not within {seconds} s: {what}"
        time.sleep(0.02)


def check_unseen(helper):
    """The first pages run at full speed without a picture, two at once; one that stays comes onto the card."""
    server = helper.server
    helper.card()
    started = time.monotonic()
    for name in ("same", "second", "third"):
        helper.ask(name)
        until(f"{name} is asked", lambda: server.asked[name])
    while not {"same", "second"} <= server.speed.keys():
        time.sleep(0.02)
        assert not helper.taken, "A check that needs nobody is shown"
        assert time.monotonic() - started < 12, "The pages do not run"
    for name in ("same", "second"):
        speed = server.speed[name]
        assert speed["frames"] > 20 * MEASURE_SECS and not speed["turns"], f"{name} is slowed down: {speed}"
    assert not server.began["third"], "Three pages run at once"
    until("the picture", lambda: helper.picture)
    stayed = time.monotonic() - started
    assert PAGE_SECS <= stayed < PAGE_SECS + 2, f"The page came onto the card after {stayed:.1f} s"
    assert (helper.told("shown", "same"), helper.told("shown", "second")) == (1, 0)
    until("the third one's turn", lambda: server.began["third"], 2)
    server.ready["third"].set()
    helper.answered("third")
    assert not helper.told("needs-input", "third"), "A check that needed nobody was for the viewer"
    assert [len(server.asked[name]) for name in ("same", "second", "third")] == [1, 1, 1], "A page was loaded again"
    return server.speed["same"]["frames"]


def check_picture(helper):
    """The picture is the page in the card's size. A page at rest costs nothing."""
    looks = helper.server.looks
    until("the box in the picture", lambda: helper.picture.box())
    assert (helper.picture.width, helper.picture.height) == USUAL
    time.sleep(0.5)
    before = helper.taken
    time.sleep(2)
    assert helper.taken == before, f"{helper.taken - before} pictures of a page in which nothing moves"

    box, page = helper.picture.box(), helper.picture.page
    helper.card(taller=60)
    until("a taller picture", lambda: helper.picture.height == USUAL[1] + 60, 2)
    until("a taller page", lambda: looks["same"]["height"] == USUAL[1] + 60, 2)
    helper.card(scale=1.5)
    until("a larger picture", lambda: (helper.picture.width, helper.picture.height) == (630, 600), 2)
    until("the same page in it", lambda: looks["same"]["height"] == USUAL[1], 2)
    until("a larger box", lambda: helper.picture.box() and abs(helper.picture.box()[1] - 1.5 * box[1]) < 4, 2)
    assert helper.picture.page == page, "Another size is no other page"
    helper.press_box("same")
    helper.card()
    until("the usual size", lambda: helper.picture.height == USUAL[1] and looks["same"]["inView"], 2)


def check_closed(helper):
    """Without a card there is no picture and the page rests. It goes on where it was, under another number."""
    looks, page = helper.server.looks, helper.picture.page
    helper.card(visible=False)
    until("no picture", lambda: helper.picture is None, 2)
    until("the page rests", lambda: looks["same"]["visibility"] == "hidden", 2)
    helper.card()
    until("the picture again", lambda: helper.picture and helper.picture.box(), 2)
    until("the page goes on", lambda: looks["same"]["visibility"] == "visible", 2)
    assert helper.picture.page > page and len(helper.server.asked["same"]) == 1


def check_turns(helper):
    """A press in the page that has just gone is not one in the next site's page."""
    server, page = helper.server, helper.picture.page
    helper.press_box("same")
    spot = helper.picture.box()
    server.ready["same"].set()
    helper.answered("same")
    until("the next site", lambda: helper.picture and helper.picture.page > page and helper.picture.box(), 4)
    server.pressed.clear()
    helper.press(page, *spot)
    time.sleep(0.5)
    assert not server.pressed, "A press went to another site than the viewer saw"
    helper.press_box("second")
    server.ready["second"].set()
    helper.answered("second")
    until("no picture at the end", lambda: helper.picture is None, 2)


def check_usual_course(helper):
    """As real sites do it: two pages go on by themselves, the third one starts before the viewer's eyes. The app
    draws everything larger here, so the page is from its start as well."""
    server, name = helper.server, "usual"
    helper.card(scale=1.5)
    helper.ask(name)
    for number, brings in ((1, None), (2, "new")):
        until(f"page {number}", lambda: len(server.began[name]) == number)
        time.sleep(1)
        assert helper.picture is None, f"Page {number} is shown"
        if brings:
            server.brings[name] = brings
        server.anew[name].set()
    until("the page with the box", lambda: len(server.began[name]) == 3, 3)
    assert len(server.asked[name]) == 3, "The app asked for a page"
    until("the box in the picture", lambda: helper.picture and helper.picture.box(), 4)
    assert helper.picture.box_width() == 450, f"The box is {helper.picture.box_width()} pixels wide"
    helper.press_box(name)
    server.ready[name].set()
    helper.answered(name)
    helper.card()


def check_hands(helper):
    """The viewer may scroll and type in the page."""
    server, name = helper.server, "hands"
    helper.ask(name)
    until("the page", lambda: server.began[name])
    helper.send("show", f"{name}.localhost", name)
    until("the box in the picture", lambda: helper.picture and helper.picture.box(), 4)
    page, before = helper.picture.page, helper.picture.box()
    helper.send("input", page, "wheel", 200, 200, 0, 60)
    until("the page scrolled", lambda: helper.picture.box() != before, 2)
    helper.send("input", page, "wheel", 200, 200, 0, -60)
    until("the page scrolled back", lambda: helper.picture.box() == before, 2)
    helper.press_box(name)
    for press in (1, 0):
        helper.send("input", page, "key", "u+78", 0, press)
    helper.send("input", page, "leave")
    time.sleep(0.2)
    assert not [line for line in helper.logs if "does not understand" in line], "The helper knows no such input"
    server.looks.pop(name)
    helper.send("cancel", name)
    until("no picture at the end", lambda: helper.picture is None, 2)


def run(helper):
    frames = check_unseen(helper)
    check_picture(helper)
    check_closed(helper)
    check_turns(helper)
    check_usual_course(helper)
    check_hands(helper)
    pages = check_pages(helper.server)
    # WebKitGTK sends calls (WebRTC) to any computer in the viewer's network, beside every proxy.
    calling = [name for name, began in helper.server.began.items() if any(page["hasCalls"] for page in began)]
    assert not calling, f"Pages could start calls: {calling}"
    print(f"All {pages} pages started visible from their first script; {frames} frames in {MEASURE_SECS} s out of sight")
    print("No page was touched, scrolled or loaded again by the app; a page at rest sends no pictures")
    print("A press reaches the box in the page the viewer sees, and no other page")
    print(f"Drawn check card: passed, {helper.taken} pictures")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("helper", type=Path)
    args = parser.parse_args()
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
        with subprocess.Popen(command, cwd=folder, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            helper = DrawnHelper(proc, folder, server)
            try:
                run(helper)
            except BaseException:
                print("".join(helper.logs[-60:]))
                raise
            finally:
                proc.stdin.close()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                server.shutdown()
        assert proc.returncode == 0, f"The helper ended with {proc.returncode}"


if __name__ == "__main__":
    assert os.name != "nt", "On Windows the page is a window: check_verify_card.py"
    main()
