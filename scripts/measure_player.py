"""Plays a local video in the real app and measures what that costs (Windows).

The app runs in a data folder of its own with a made-up plugin, whose "runtime" is this file started
with --runtime. It offers one film, whose link is served from this PC, so the whole way a video
takes is used: Home, title page, link search, stream check, player. Nothing of the real data folder
is touched and nothing leaves the PC. Needs a JDK (`javac`) and, for pictures, Pillow.

    python scripts/measure_player.py <cloudstream.exe> <video> [--seconds 10] [--picture out.png]
        [--also <video>=<lines> ...] [--cores 2] [--power 50] [--busy 4] [--env NAME=VALUE ...] [--keep-controls]
        [--setting preferred_resolution=2160p]

--also offers more sources of the film, so the choice between them can be watched. --cores, --power
and --busy make this PC behave like a small one that is also busy with a plugin. Use a clip with a
sound track: without one mpv plays slower instead of leaving pictures out.
"""

import argparse
import csv
import ctypes
import json
import os
import re
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import zipfile
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PROVIDER = "SampleCine"
FILM = {"name": "Sample Film", "url": "https://sample.test/film", "apiName": PROVIDER, "type": "Movie"}
KEY_DOWN, KEY_UP = 0x100, 0x101
DOWN, ENTER = 0x28, 0x0D
CYCLES_PER_SECOND_GUESS_WINDOW = 0.5


# --- the made-up plugin runtime -----------------------------------------------------------------


def runtime_reply(method, params, sources):
    """What the plugin runtime answers for a film with `sources` (address, lines); None is an empty answer."""
    if method == "load_extension":
        return [
            {
                "name": PROVIDER,
                "mainUrl": "https://sample.test",
                "lang": "en",
                "types": ["Movie"],
                "hasMainPage": True,
                "mainPage": [{"name": "Films", "data": "films", "horizontalImages": False}],
            }
        ]
    if method == "main_page":
        return {"items": [{"name": "Films", "list": [FILM], "isHorizontalImages": False}], "hasNext": False}
    if method == "load":
        return {**FILM, "dataUrl": "film-data", "plot": "A local file.", "comingSoon": False}
    if method == "start_link_search":
        return "search-1"
    if method == "poll_link_search":
        links = [link(*source) for source in sources[params.get("fromLink", 0) :]]
        return {
            "links": links,
            "subtitles": [],
            "nextLink": len(sources),
            "nextSubtitle": 0,
            "done": True,
            "success": True,
            "failure": None,
        }
    if method == "take_added_repositories":
        return []
    return {"ping": "pong", "set_debug_logging": params.get("enabled")}.get(method)


def link(video_url, lines):
    """One stream of the film, the way a plugin reports it."""
    return {
        "source": "Local",
        "name": f"Local {lines}p",
        "url": video_url,
        "referer": "",
        "quality": lines,
        "headers": {},
        "extractorData": None,
        "type": "VIDEO",
        "audioTracks": [],
    }


def run_runtime(arguments):
    """Speaks the sidecar's JSON lines on stdin and stdout until the app closes them. `arguments` are
    how many threads to keep busy once streams are looked for, then address and lines per source."""
    busy, *rest = arguments
    sources = [(url, int(lines)) for url, lines in zip(rest[::2], rest[1::2])]
    for line in sys.stdin:
        request = json.loads(line)
        result = runtime_reply(request.get("method"), request.get("params") or {}, sources)
        if request.get("method") == "start_link_search":
            for _ in range(int(busy)):
                subprocess.Popen([sys.executable, "-c", "while True: pass"])  # ends with the app's job
        print(json.dumps({"id": request.get("id"), "result": result}), flush=True)


# The app starts plugins as `java -classpath <lib/*.jar> sidecar.SidecarMainKt`: this hands over to
# the made-up runtime above.
JAVA_STARTER = """package sidecar;
public class SidecarMainKt {
    public static void main(String[] args) throws Exception {
        String[] command = System.getenv("CS_MEASURE_RUNTIME").split("[|]");
        System.exit(new ProcessBuilder(command).inheritIO().start().waitFor());
    }
}
"""


def make_sidecar(folder):
    """Builds a sidecar install in `folder` that the app can start."""
    source = folder / "source" / "sidecar" / "SidecarMainKt.java"
    source.parent.mkdir(parents=True)
    source.write_text(JAVA_STARTER, encoding="utf-8")
    subprocess.run(["javac", "--release", "21", str(source)], check=True)
    (folder / "bin").mkdir()
    (folder / "bin" / "cs-sidecar.bat").write_text("", encoding="utf-8")
    (folder / "lib").mkdir()
    with zipfile.ZipFile(folder / "lib" / "runtime.jar", "w") as jar:
        jar.write(source.with_suffix(".class"), "sidecar/SidecarMainKt.class")


# --- the local video host -----------------------------------------------------------------------


def parse_range(header, size):
    """The first and last byte a `Range` header asks for, or None for the whole file."""
    match = re.fullmatch(r"bytes=(\d+)-(\d*)", header or "")
    if not match or int(match[1]) >= size:
        return None
    last = int(match[2]) if match[2] else size - 1
    return int(match[1]), min(last, size - 1)


def serve_video(path, latency):
    """Serves `path` with ranges on a free port, each answer `latency` seconds late; returns the address."""
    size = path.stat().st_size

    class Handler(BaseHTTPRequestHandler):
        """Answers every address with the video."""

        protocol_version = "HTTP/1.1"

        def do_GET(self):  # noqa: N802 (the name http.server calls)
            """Sends the file, or the part that was asked for."""
            time.sleep(latency)
            part = parse_range(self.headers.get("Range"), size)
            first, last = part or (0, size - 1)
            self.send_response(206 if part else 200)
            self.send_header("Content-Type", "video/x-matroska")
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Length", str(last - first + 1))
            if part:
                self.send_header("Content-Range", f"bytes {first}-{last}/{size}")
            self.end_headers()
            try:
                with path.open("rb") as file:
                    file.seek(first)
                    left = last - first + 1
                    while left > 0 and (chunk := file.read(min(left, 1 << 18))):
                        self.wfile.write(chunk)
                        left -= len(chunk)
            except OSError:
                self.close_connection = True  # the player stopped reading

        def log_message(self, *_args):
            """Keeps the terminal quiet."""

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return f"http://127.0.0.1:{server.server_port}/sample.mkv"


# --- the app ------------------------------------------------------------------------------------

USER = ctypes.WinDLL("user32") if os.name == "nt" else None
KERNEL = ctypes.WinDLL("kernel32") if os.name == "nt" else None


def windows_of(pid):
    """The visible top-level windows of a process that have a title."""
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(window, _):
        owner = wintypes.DWORD()
        USER.GetWindowThreadProcessId(window, ctypes.byref(owner))
        if owner.value == pid and USER.IsWindowVisible(window) and USER.GetWindowTextLengthW(window):
            found.append(window)
        return True

    USER.EnumWindows(each, 0)
    return found


def wait_for(what, test, seconds):
    """Waits until `test` gives something true and returns it."""
    end = time.time() + seconds
    while time.time() < end:
        if value := test():
            return value
        time.sleep(0.05)
    raise SystemExit(f"{what}: not within {seconds} s")


def press(window, key):
    """Presses a key in the app's window, whatever window the viewer is using."""
    USER.PostMessageW(window, KEY_DOWN, key, 0)
    time.sleep(0.03)
    USER.PostMessageW(window, KEY_UP, key, 0xC0000001 - (1 << 32))
    time.sleep(0.4)


def open_process(pid):
    """A handle that may ask for a process's figures."""
    KERNEL.OpenProcess.restype = wintypes.HANDLE
    return wintypes.HANDLE(KERNEL.OpenProcess(0x1000 | 0x0010, False, pid))


def make_small(pid, cores, power):
    """Gives the app, and the plugin it starts, only what a small PC has: `cores` threads, and
    `power` percent of one thread's time (0 leaves either as it is)."""
    may_set = wintypes.HANDLE(KERNEL.OpenProcess(0x0001 | 0x0100 | 0x0200 | 0x0400, False, pid))
    if cores:
        wanted = ((1 << cores) - 1) << 4
        KERNEL.SetProcessAffinityMask(may_set, ctypes.c_size_t(wanted))
    if power:
        KERNEL.CreateJobObjectW.restype = wintypes.HANDLE
        job = wintypes.HANDLE(KERNEL.CreateJobObjectW(None, None))
        cap = (wintypes.DWORD * 2)(0x1 | 0x4, share_of_all_threads(power, os.cpu_count()))
        if not (KERNEL.SetInformationJobObject(job, 15, cap, 8) and KERNEL.AssignProcessToJobObject(job, may_set)):
            raise SystemExit("Windows did not limit the app's processor time")


def share_of_all_threads(power, threads):
    """`power` percent of one thread as Windows counts it: hundredths of a percent of them all."""
    return max(1, round(power * 100 / threads))


def cycles(handle):
    """Processor cycles used so far. The usual CPU times miss work shorter than a clock tick."""
    value = ctypes.c_uint64()
    KERNEL.QueryProcessCycleTime(handle, ctypes.byref(value))
    return value.value


def cycles_per_second():
    """How many of those cycles one busy core uses in a second."""
    me = open_process(os.getpid())
    start, begun = time.perf_counter(), cycles(me)
    while time.perf_counter() - start < CYCLES_PER_SECOND_GUESS_WINDOW:
        pass
    return (cycles(me) - begun) / (time.perf_counter() - start)


def graphics_use(pid, seconds):
    """Graphics work (percent per engine) and memory (MiB) of a process, from Windows' counters."""
    names = ",".join(
        f"'{counter}'"
        for counter in (
            rf"\GPU Engine(pid_{pid}_*)\Utilization Percentage",
            rf"\GPU Process Memory(pid_{pid}_*)\Dedicated Usage",
            rf"\GPU Process Memory(pid_{pid}_*)\Shared Usage",
            r"\Process(cloudstream)\Working Set - Private",
            r"\Process(cloudstream)\Private Bytes",
        )
    )
    command = (
        f"(Get-Counter {names} -SampleInterval {seconds} -MaxSamples 1 -ErrorAction SilentlyContinue)"
        ".CounterSamples | % { $_.Path + '|' + $_.CookedValue }"
    )
    output = subprocess.run(["powershell", "-NoProfile", "-Command", command], capture_output=True, text=True, check=False)
    return add_up(output.stdout)


def running_apps(tasks):
    """The process ids of every running CloudStream, from what `tasklist` prints."""
    return [row[1] for row in csv.reader(tasks.splitlines()) if row and row[0].lower() == "cloudstream.exe"]


def add_up(counters):
    """Adds the counter lines (`path|value`) up per kind."""
    totals = {}
    for line in counters.splitlines():
        path, _, value = line.rpartition("|")
        if not path:
            continue
        engine = re.search(r"engtype_([^)]*)\)", path)
        name = engine[1] if engine else path.rpartition("\\")[2]
        scale = 1 if engine else 1 / 2**20
        totals[name] = totals.get(name, 0) + float(value) * scale
    return {name: round(total, 1) for name, total in totals.items() if total >= 0.05}


def prepare_data(app, environment, data, settings=()):
    """Lets the app make its data folder, then puts the made-up plugin and `settings` in it."""
    first = subprocess.Popen([app], env=environment, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    database = data / "cloudstream.db"
    wait_for("the app's first window", lambda: windows_of(first.pid), 20)
    wait_for("the database", database.is_file, 10)
    first.kill()
    first.wait()
    (data / "extensions").mkdir(exist_ok=True)
    (data / "extensions" / f"{PROVIDER}.cs3").write_bytes(b"PK\x05\x06" + bytes(18))
    # The plugin is trusted and never ran before: say that its data is on that side already, for the
    # made-up sidecar has nothing to hand over (`extension_runtime::plugin_homes`).
    homes = data / "sidecar_trusted" / "plugin_homes"
    homes.mkdir(parents=True, exist_ok=True)
    (homes / f"{PROVIDER}.json").write_text('{"side": "trusted", "leftovers": false}', encoding="utf-8")
    with sqlite3.connect(database) as connection:
        connection.execute(
            "INSERT INTO installed_extensions (file_name, internal_name, version, trusted, declared_types)"
            " VALUES (?, ?, 1, 1, ?)",
            (f"{PROVIDER}.cs3", PROVIDER, '["Movie"]'),
        )
        connection.executemany(
            "INSERT OR REPLACE INTO settings VALUES (?, ?)", [("home_provider", PROVIDER), *settings]
        )
    connection.close()


def picture(window, target):
    """Saves what the window shows, even when others cover it (needs Pillow)."""
    from PIL import Image  # only needed here

    gdi = ctypes.WinDLL("gdi32")
    for function in (USER.GetDC, gdi.CreateCompatibleDC, gdi.CreateCompatibleBitmap, gdi.SelectObject):
        function.restype = ctypes.c_void_p
    box = wintypes.RECT()
    USER.GetClientRect(window, ctypes.byref(box))
    width, height = box.right, box.bottom
    screen = ctypes.c_void_p(USER.GetDC(None))
    memory = ctypes.c_void_p(gdi.CreateCompatibleDC(screen))
    bitmap = ctypes.c_void_p(gdi.CreateCompatibleBitmap(screen, width, height))
    gdi.SelectObject(memory, bitmap)
    USER.PrintWindow(window, memory, 3)  # client area only, with what the graphics card drew
    header = (ctypes.c_uint32 * 10)(40, width, (-height) & 0xFFFFFFFF, 1 | (32 << 16))
    pixels = ctypes.create_string_buffer(width * height * 4)
    gdi.GetDIBits(memory, bitmap, 0, height, pixels, header, 0)
    Image.frombuffer("RGB", (width, height), pixels, "raw", "BGRX", 0, 1).save(target)


def play(options, environment, data):
    """Starts the app, plays the film and prints the figures."""
    log = data / "logs" / "cloudstream.log"
    app = subprocess.Popen([options.app], env=environment, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        make_small(app.pid, options.cores, options.power)
        window = wait_for("the app's window", lambda: windows_of(app.pid), 20)[0]
        begun = log.stat().st_size if log.is_file() else 0
        logged = lambda text: text in log.read_bytes()[begun:]  # noqa: E731
        time.sleep(5)
        for key in (DOWN, DOWN, ENTER):
            press(window, key)
        time.sleep(2)
        press(window, ENTER)
        if options.picture_before:
            picture(window, options.picture_before)
        try:
            wait_for("the video", lambda: logged(b"stream loaded"), 15)
        except SystemExit:
            print(log.read_text(encoding="utf-8", errors="replace"))
            raise
        time.sleep(0.5 if options.keep_controls else 5)
        measure(app.pid, options.seconds)
        if options.picture:
            picture(window, options.picture)
        press(window, 0x1B)
        time.sleep(1.5)
    finally:
        app.kill()
        app.wait()
    for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
        if re.search(r"playback (health|diagnostics)|interface pauses|zero-copy|video output|software|direct video|draws the window|surface|WARN|ERROR", line):
            print("  log:", line[28:])


def measure(pid, seconds):
    """Prints processor, graphics and memory use over `seconds`."""
    handle = open_process(pid)
    busy_core = cycles_per_second()
    start, begun = time.perf_counter(), cycles(handle)
    used = graphics_use(pid, seconds)
    share = (cycles(handle) - begun) / (time.perf_counter() - start) / busy_core
    print(f"  processor: {share * 100:.1f} % of one core")
    print("  graphics and memory:", ", ".join(f"{name} {value}" for name, value in sorted(used.items())))


def main():
    """Reads the arguments and runs one measurement."""
    if sys.argv[1:2] == ["--runtime"]:
        run_runtime(sys.argv[2:])
        return
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("app")
    parser.add_argument("video", type=Path)
    parser.add_argument("--seconds", type=int, default=8)
    parser.add_argument("--latency", type=float, default=0.3, help="seconds before the host answers")
    parser.add_argument("--cores", type=int, default=0, help="let the app and its plugin use only this many threads")
    parser.add_argument("--power", type=int, default=0, help="percent of one thread's time the app gets")
    parser.add_argument("--also", action="append", default=[], metavar="VIDEO=LINES", help="another source of the film")
    parser.add_argument("--busy", type=int, default=0, help="threads the plugin keeps busy while the video plays")
    parser.add_argument("--setting", action="append", default=[], metavar="NAME=VALUE", help="a setting of the app")
    parser.add_argument("--env", action="append", default=[], metavar="NAME=VALUE")
    parser.add_argument("--picture", help="save what the window shows while the video plays")
    parser.add_argument("--picture-before", help="save what the window shows when Play is pressed")
    parser.add_argument("--keep-controls", action="store_true", help="measure while the controls still show")
    options = parser.parse_args()
    if os.name != "nt":
        raise SystemExit("this measurement needs Windows (see scripts/memwatch.py for Linux)")
    if others := running_apps(subprocess.run(["tasklist", "/fo", "csv", "/nh"], capture_output=True, text=True).stdout):
        raise SystemExit(f"close CloudStream first (process {', '.join(others)}): its memory would be measured instead")
    USER.SetProcessDPIAware()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        data, sidecar = Path(folder) / "data", Path(folder) / "sidecar"
        data.mkdir()
        make_sidecar(sidecar)
        runtime = [sys.executable, str(Path(__file__).resolve()), "--runtime", str(options.busy)]
        for entry in [f"{options.video}=1440", *options.also]:
            video, _, lines = entry.rpartition("=")
            runtime += [serve_video(Path(video), options.latency), lines]
        environment = dict(os.environ, CS_DATA_DIR=str(data), CS_SIDECAR_HOME=str(sidecar), CS_MEASURE_RUNTIME="|".join(runtime))
        environment.update(entry.split("=", 1) for entry in options.env)
        prepare_data(options.app, environment, data, [entry.split("=", 1) for entry in options.setting])
        play(options, environment, data)


if __name__ == "__main__":
    main()
