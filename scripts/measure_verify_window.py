"""Measure the memory of the Cloudflare helper while it works like a source fetch does.

Starts `cloudstream-verify` against the local test site of check_verify_window.py, then at once opens
three verification windows (three origins, passed without the viewer) and two hidden resolve windows
(kept open until their time limit), the load seen in a real source fetch. It samples the helper's whole
process tree (WebView2 on Windows, WebKitGTK on Linux) and prints:

* peak: the most the tree used while everything was open;
* settled: once the resolves ended and the verified windows went quiet (slimmed);
* released: after the verified windows were let go (the helper itself may stay).

On Windows memory is the private working set, the "Memory" column of Task Manager, summed over the
tree, with commit (private bytes) reported beside it. On Linux memory is PSS + SwapPss summed over
the helper's process tree from `/proc` via `memwatch.py`, with private bytes and DRM GPU memory
reported beside it.

Usage:  python3 scripts/measure_verify_window.py target/debug/cloudstream-verify [--seconds 150]
                                                 [--label baseline] [--json out.json]
"""

import argparse
import base64
import json
import os
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Event, Thread

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_verify_window import HOST, Helper, Page  # noqa: E402
import memwatch  # noqa: E402

VERIFY_HOSTS = ("127.0.0.1", "localhost", "sub.localhost")
RESOLVES = ("mem1", "mem2")
RESOLVE_TIMEOUT_MS = 20_000
SAMPLE_QUERY = (
    "Get-CimInstance Win32_PerfFormattedData_PerfProc_Process "
    "-Property IDProcess,CreatingProcessID,WorkingSetPrivate,PrivateBytes,Name | "
    "Select-Object IDProcess,CreatingProcessID,WorkingSetPrivate,PrivateBytes,Name | ConvertTo-Json -Compress"
)


def summarize_linux_snapshot(snap):
    """Aggregate one `memwatch.AppSnapshot` into (pss+swappss MiB, private MiB, count, gpu MiB, by_name)."""
    if snap is None:
        return 0.0, 0.0, 0, 0.0, {}
    private_bytes = sum(
        proc.memory.private_bytes for proc in snap.processes if proc.memory is not None
    )
    by_name_raw = {}
    for proc in snap.processes:
        entry = by_name_raw.setdefault(proc.name, [0, 0])
        entry[0] += 1
        if proc.footprint_bytes is not None:
            entry[1] += proc.footprint_bytes
    by_name = {
        name: {"count": vals[0], "mib": round(vals[1] / memwatch.MIB, 1)}
        for name, vals in sorted(by_name_raw.items())
    }
    return (
        snap.total_footprint_bytes / memwatch.MIB,
        private_bytes / memwatch.MIB,
        len(snap.processes),
        snap.total_gpu_bytes / memwatch.MIB,
        by_name,
    )


def tree_mib_windows(root_pid):
    """Private working set and commit of `root_pid` and every process under it, in MiB, and the count."""
    output = subprocess.run(
        ["powershell.exe", "-NoLogo", "-NoProfile", "-Command", SAMPLE_QUERY],
        capture_output=True, text=True, check=True,
    ).stdout
    rows = json.loads(output or "[]")
    rows = rows if isinstance(rows, list) else [rows]
    children = defaultdict(list)
    size, commit = {}, {}
    for row in rows:
        pid = int(row["IDProcess"])
        if pid == 0:
            continue  # the Idle and _Total rows
        children[int(row["CreatingProcessID"])].append(pid)
        size[pid] = int(row["WorkingSetPrivate"] or 0)
        commit[pid] = int(row["PrivateBytes"] or 0)
    seen, todo = set(), [root_pid]
    while todo:
        pid = todo.pop()
        if pid in seen or pid not in size:
            continue
        seen.add(pid)
        todo.extend(children[pid])
    mib = 1024 * 1024
    return sum(size[pid] for pid in seen) / mib, sum(commit[pid] for pid in seen) / mib, len(seen), 0.0, {}


def tree_mib(root_pid):
    """Sample `root_pid` and its descendants using Win32 perf counters (Windows) or memwatch /proc (Linux)."""
    if os.name == "nt":
        return tree_mib_windows(root_pid)
    return summarize_linux_snapshot(memwatch.sample_app(root_pid, include_regions=False))


def start_verifications(helper):
    for host in VERIFY_HOSTS:
        request = "mem-" + host.replace(".", "-")
        helper.start(request, path=f"/challenge/{request}", mode="verify", host=host)
        helper.server.ready[request].set()


def start_resolve(helper, req_id):
    script = base64.b64encode(b"document.title").decode("ascii")
    body = (
        f"id={req_id}\nurl=http://{HOST}:{helper.server.server_port}/resolve-page\nmethod=GET\n"
        "interceptUrl=never-matches-anything\n"
        f"script={script}\ntimeoutMs={RESOLVE_TIMEOUT_MS}\n"
    )
    pending = helper.folder / f"resolve-{req_id}.tmp"
    pending.write_text(body, encoding="utf-8")
    pending.rename(helper.folder / f"resolve-{req_id}.txt")
    helper.send("resolve", req_id)


def answer_resolve_events(helper, stop):
    """Lets every intercepted request of the resolves go on, as the sidecar does for non-matches."""
    answered = set()
    while not stop.is_set():
        for event in helper.folder.glob("resolveevent-*.txt"):
            key = event.name.removeprefix("resolveevent-").removesuffix(".txt")
            if key in answered:
                continue
            answered.add(key)
            reply = helper.folder / f"resolvereply-{key}.tmp"
            reply.write_text("action=continue\n", encoding="utf-8")
            reply.rename(helper.folder / f"resolvereply-{key}.txt")
        time.sleep(0.025)


def sample(helper, seconds):
    series = []
    details = []
    started = time.monotonic()
    while time.monotonic() - started < seconds:
        mib, secondary, count, gpu_mib, by_name = tree_mib(helper.proc.pid)
        elapsed = round(time.monotonic() - started, 1)
        series.append((elapsed, round(mib, 1), count, round(secondary, 1)))
        details.append((elapsed, round(gpu_mib, 1), by_name))
        if os.name == "nt":
            print(
                f"  t={elapsed:6.1f}s  {mib:7.1f} MiB  commit {secondary:7.1f} MiB  processes={count}",
                flush=True,
            )
        else:
            print(
                f"  t={elapsed:6.1f}s  pss {mib:7.1f} MiB  priv {secondary:7.1f} MiB  "
                f"gpu {gpu_mib:6.1f} MiB  processes={count}",
                flush=True,
            )
        time.sleep(1.0)
    return series, details


def summarize(series, label, details=None, is_windows=None):
    if is_windows is None:
        is_windows = os.name == "nt"
    resolves_end = RESOLVE_TIMEOUT_MS / 1000 + 15  # time limit, then slimming after 10 s quiet
    settled = [row for row in series if resolves_end <= row[0] <= resolves_end + 15]
    released = [row for row in series if row[0] >= series[-1][0] - 10]

    def mean(rows, column):
        return round(sum(row[column] for row in rows) / len(rows), 1) if rows else None

    report = {
        "label": label,
        "metric": "working_set_private" if is_windows else "pss_plus_swappss",
        "peak_mib": max(row[1] for row in series),
        "peak_commit_mib": max(row[3] for row in series),
        "peak_processes": max(row[2] for row in series),
        "settled_mib": mean(settled, 1),
        "settled_commit_mib": mean(settled, 3),
        "settled_processes": mean(settled, 2),
        "released_mib": mean(released, 1),
        "released_commit_mib": mean(released, 3),
        "released_processes": mean(released, 2),
        "series": series,
    }
    if not is_windows and details:
        peak_idx = max(range(len(series)), key=lambda i: series[i][1])
        report["peak_gpu_mib"] = max(item[1] for item in details)
        report["peak_by_name"] = details[peak_idx][2]
        settled_idx = [i for i, row in enumerate(series) if resolves_end <= row[0] <= resolves_end + 15]
        if settled_idx:
            report["settled_by_name"] = details[settled_idx[-1]][2]
        report["released_by_name"] = details[-1][2]
    return report


def run(args, server):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        folder = Path(temporary)
        resolve_profiles = folder / "resolve_profiles"
        command = [args.helper.resolve(), "--exchange", folder, "--profile", folder / "profile",
                   "--resolve-profiles", resolve_profiles, *args.helper_args]
        flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
        with subprocess.Popen(
            command, cwd=folder, creationflags=flags, stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, text=True, encoding="utf-8",
        ) as proc:
            helper = Helper(proc, folder, server, resolve_profiles=resolve_profiles)
            stop = Event()
            Thread(target=answer_resolve_events, args=(helper, stop), daemon=True).start()
            try:
                for req_id in RESOLVES:
                    start_resolve(helper, req_id)
                start_verifications(helper)
                series, details = sample(helper, args.seconds)
            finally:
                stop.set()
                proc.stdin.close()
                try:
                    proc.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    proc.kill()
    return summarize(series, args.label, details=details)


def main():
    if os.name != "nt" and not sys.platform.startswith("linux"):
        sys.exit("This measures the Cloudflare helper on Windows or Linux.")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("helper", type=Path)
    parser.add_argument("--seconds", type=float, default=150)
    parser.add_argument("--label", default="run")
    parser.add_argument("--json", type=Path)
    parser.add_argument("helper_args", nargs="*", help="extra helper arguments (after --)")
    args = parser.parse_args()
    with ThreadingHTTPServer((HOST, 0), Page) as server:
        server.ready = defaultdict(Event)
        server.exposed = Event()
        server.resolve_blocked_hit = Event()
        server.resolve_headers = {}
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            report = run(args, server)
        finally:
            server.shutdown()
    print(json.dumps({key: value for key, value in report.items() if key != "series"}, indent=2))
    if args.json:
        args.json.write_text(json.dumps(report, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
