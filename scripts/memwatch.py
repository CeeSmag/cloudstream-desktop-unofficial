#!/usr/bin/env python3
"""Lightweight, zero-dependency terminal memory monitor for CloudStream.

Reads kernel process data directly (Linux /proc; no app instrumentation, no
changes to CloudStream). Designed both for live human inspection and fast
machine/AI reads (--once, --json, --record).

Examples:
    python3 scripts/memwatch.py                 # live TUI (q quits)
    python3 scripts/memwatch.py --once          # instant table for human/AI
    python3 scripts/memwatch.py --json          # instant structured JSON for AI
    python3 scripts/memwatch.py --once --regions
    python3 scripts/memwatch.py --record out.jsonl --duration 60 --interval 1000
"""

from __future__ import annotations

import argparse
import json
import os
import re
import select
import shutil
import sys
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

MIB = 1024 * 1024
KIB = 1024
APP_NAMES = {"cloudstream", "cloudstream.exe"}
HELPER_NAMES = {"cloudstream-verify", "cloudstream-ver", "cloudstream-verify.exe"}
JVM_NAMES = {"cloudstream-jvm", "java", "java.exe", "javaw.exe"}

UNIT_MULTIPLIERS = {
    "b": 1,
    "kib": 1024,
    "kb": 1024,
    "mib": 1024 * 1024,
    "mb": 1024 * 1024,
    "gib": 1024 * 1024 * 1024,
    "gb": 1024 * 1024 * 1024,
}


@dataclass(frozen=True)
class ProcBasic:
    pid: int
    ppid: int
    name: str
    cmdline: list[str]
    exe: str | None = None


@dataclass(frozen=True)
class Rollup:
    rss_bytes: int = 0
    pss_bytes: int = 0
    pss_anon_bytes: int = 0
    pss_file_bytes: int = 0
    pss_shmem_bytes: int = 0
    private_bytes: int = 0
    swap_pss_bytes: int = 0
    swap_exact: bool = True

    @property
    def footprint_bytes(self) -> int:
        return self.pss_bytes + self.swap_pss_bytes


@dataclass(frozen=True)
class GpuClient:
    driver: str
    pdev: str
    client_id: str
    regions: dict[str, int]  # region name -> resident bytes

    @property
    def total_bytes(self) -> int:
        return sum(self.regions.values())


@dataclass(frozen=True)
class RegionGroup:
    label: str
    kind: str
    pss_bytes: int
    swap_pss_bytes: int
    mappings: int

    @property
    def footprint_bytes(self) -> int:
        return self.pss_bytes + self.swap_pss_bytes


@dataclass(frozen=True)
class MountStatus:
    mount_point: str
    in_use: bool


@dataclass
class ProcSnapshot:
    pid: int
    ppid: int
    name: str
    role: str
    depth: int
    memory: Rollup | None
    memory_error: str | None = None
    gpu_bytes: int | None = None
    gpu_regions: dict[str, int] = field(default_factory=dict)
    gpu_error: str | None = None
    regions: list[RegionGroup] | None = None

    @property
    def footprint_bytes(self) -> int | None:
        return self.memory.footprint_bytes if self.memory is not None else None


@dataclass
class AppSnapshot:
    taken_at_ms: int
    app_pid: int
    appimage: str | None
    processes: list[ProcSnapshot]
    mounts: list[MountStatus]

    @property
    def total_footprint_bytes(self) -> int:
        return sum(p.footprint_bytes for p in self.processes if p.footprint_bytes is not None)

    @property
    def total_pss_bytes(self) -> int:
        return sum(p.memory.pss_bytes for p in self.processes if p.memory is not None)

    @property
    def total_swap_bytes(self) -> int:
        return sum(p.memory.swap_pss_bytes for p in self.processes if p.memory is not None)

    @property
    def total_gpu_bytes(self) -> int:
        return sum(p.gpu_bytes for p in self.processes if p.gpu_bytes is not None)

    @property
    def unread_count(self) -> int:
        return sum(1 for p in self.processes if p.memory is None)


# --- Pure parsers (tested in scripts/memwatch_test.py) -------------------------------------------


def parse_proc_stat(text: str) -> tuple[int, str, int] | None:
    """Parse /proc/<pid>/stat -> (pid, comm, ppid), handling spaces/parens in comm."""
    open_idx = text.find("(")
    close_idx = text.rfind(")")
    if open_idx <= 0 or close_idx <= open_idx:
        return None
    try:
        pid = int(text[:open_idx].strip())
    except ValueError:
        return None
    comm = text[open_idx + 1 : close_idx]
    rest = text[close_idx + 1 :].split()
    if len(rest) < 2:
        return None
    try:
        ppid = int(rest[1])
    except ValueError:
        return None
    return pid, comm, ppid


def parse_smaps_rollup(text: str) -> Rollup:
    """Parse /proc/<pid>/smaps_rollup into exact byte counts."""
    values: dict[str, int] = {}
    for line in text.splitlines():
        if ":" not in line:
            continue
        key, rest = line.split(":", 1)
        parts = rest.split()
        if not parts:
            continue
        try:
            values[key.strip()] = int(parts[0]) * KIB
        except ValueError:
            continue
    swap_exact = "SwapPss" in values
    swap_pss = values.get("SwapPss", values.get("Swap", 0))
    private = values.get("Private_Clean", 0) + values.get("Private_Dirty", 0)
    return Rollup(
        rss_bytes=values.get("Rss", 0),
        pss_bytes=values.get("Pss", 0),
        pss_anon_bytes=values.get("Pss_Anon", 0),
        pss_file_bytes=values.get("Pss_File", 0),
        pss_shmem_bytes=values.get("Pss_Shmem", 0),
        private_bytes=private,
        swap_pss_bytes=swap_pss,
        swap_exact=swap_exact,
    )


def parse_size_with_unit(text: str) -> int | None:
    """Parse e.g. '280 MiB' or '1240 KiB' -> bytes."""
    parts = text.strip().split()
    if not parts:
        return None
    try:
        amount = float(parts[0])
    except ValueError:
        return None
    unit = parts[1].lower() if len(parts) >= 2 else "b"
    mult = UNIT_MULTIPLIERS.get(unit)
    if mult is None:
        return None
    return int(round(amount * mult))


def parse_drm_fdinfo(text: str) -> GpuClient | None:
    """Parse one /proc/<pid>/fdinfo/<fd> file; returns None if not a DRM client."""
    driver = ""
    pdev = ""
    client_id = ""
    resident: dict[str, int] = {}
    legacy: dict[str, int] = {}
    for line in text.splitlines():
        if ":" not in line:
            continue
        key, val = line.split(":", 1)
        key = key.strip()
        val = val.strip()
        if key == "drm-driver":
            driver = val
        elif key == "drm-pdev":
            pdev = val
        elif key == "drm-client-id":
            client_id = val
        elif key.startswith("drm-resident-"):
            size = parse_size_with_unit(val)
            if size is not None:
                resident[key[len("drm-resident-") :]] = size
        elif key.startswith("drm-memory-"):
            size = parse_size_with_unit(val)
            if size is not None:
                legacy[key[len("drm-memory-") :]] = size
    if not driver or not client_id:
        return None
    regions = {k: v for k, v in (resident or legacy).items() if v > 0}
    if not regions:
        return None
    return GpuClient(driver=driver, pdev=pdev, client_id=client_id, regions=regions)


def dedupe_gpu_clients(clients: list[GpuClient]) -> list[GpuClient]:
    """Count each (pdev, client_id) DRM client once even if open on multiple fds."""
    seen: dict[tuple[str, str], GpuClient] = {}
    for client in clients:
        key = (client.pdev, client.client_id)
        prev = seen.get(key)
        if prev is None or client.total_bytes > prev.total_bytes:
            seen[key] = client
    return list(seen.values())


def classify_mapping(path: str, exe: str | None) -> tuple[str, str]:
    """Classify one /proc/<pid>/smaps mapping path into (kind, label)."""
    if not path or path.startswith("[anon:"):
        return ("anonymous", path or "[anonymous]")
    if path == "[heap]":
        return ("brk heap", "[heap]")
    if path.startswith("[stack"):
        return ("stack", "[stack]")
    if path in ("[vdso]", "[vvar]", "[vsyscall]"):
        return ("kernel", path)
    if path.startswith(("/dev/dri/", "/anon_inode:dmabuf")):
        return ("gpu map", os.path.basename(path) or path)
    if path.startswith(("/memfd:", "/dev/shm/", "/SYSV")):
        return ("shared", path.split()[0])
    if exe and path == exe:
        return ("program", os.path.basename(path))
    if ".so" in os.path.basename(path):
        origin = "lib appimage" if "/.mount_" in path else "lib system"
        return (origin, os.path.basename(path))
    if path.endswith((".ttf", ".otf", ".ttc", ".woff", ".woff2")):
        return ("font", os.path.basename(path))
    return ("file", os.path.basename(path) or path)


def parse_smaps_regions(text: str, exe: str | None = None, limit: int = 12) -> list[RegionGroup]:
    """Group /proc/<pid>/smaps entries by (kind, label), sorted largest footprint first."""
    groups: dict[tuple[str, str], list[int]] = {}
    current_key: tuple[str, str] | None = None
    header_re = re.compile(r"^[0-9a-fA-F]+-[0-9a-fA-F]+\s+\S+\s+[0-9a-fA-F]+\s+\S+\s+\d+\s*(.*)$")
    for line in text.splitlines():
        match = header_re.match(line)
        if match:
            path = match.group(1).strip()
            current_key = classify_mapping(path, exe)
            entry = groups.setdefault(current_key, [0, 0, 0])
            entry[2] += 1
            continue
        if current_key is None or ":" not in line:
            continue
        key, rest = line.split(":", 1)
        key = key.strip()
        if key == "Pss":
            groups[current_key][0] += int(rest.split()[0]) * KIB
        elif key == "SwapPss":
            groups[current_key][1] += int(rest.split()[0]) * KIB
    result = [
        RegionGroup(label=label, kind=kind, pss_bytes=vals[0], swap_pss_bytes=vals[1], mappings=vals[2])
        for (kind, label), vals in groups.items()
        if vals[0] + vals[1] > 0
    ]
    result.sort(key=lambda g: g.footprint_bytes, reverse=True)
    return result[:limit]


def classify_tree(
    all_procs: list[ProcBasic], app_pid: int, appimage: str | None
) -> list[tuple[ProcBasic, str, int]]:
    """Classify app descendants by ancestry only + AppImage runtime siblings."""
    by_pid = {p.pid: p for p in all_procs}
    children: dict[int, list[ProcBasic]] = {}
    for proc in all_procs:
        children.setdefault(proc.ppid, []).append(proc)
    for kids in children.values():
        kids.sort(key=lambda p: p.pid)

    result: list[tuple[ProcBasic, str, int]] = []
    visited: set[int] = set()

    def walk(proc: ProcBasic, depth: int, under_helper: bool) -> None:
        if proc.pid in visited:
            return
        visited.add(proc.pid)
        if depth == 0:
            role = "app"
            next_under_helper = False
        elif under_helper:
            role = "webview"
            next_under_helper = True
        elif proc.name in HELPER_NAMES:
            role = "webview helper"
            next_under_helper = True
        elif proc.name in JVM_NAMES or any("cs-sidecar" in arg for arg in proc.cmdline):
            role = "plugin jvm"
            next_under_helper = False
        else:
            role = "child"
            next_under_helper = False
        result.append((proc, role, depth))
        for child in children.get(proc.pid, []):
            walk(child, depth + 1, next_under_helper)

    root = by_pid.get(app_pid)
    if root is not None:
        walk(root, 0, False)

    if appimage:
        for proc in sorted(all_procs, key=lambda p: p.pid):
            if proc.pid not in visited and proc.cmdline and proc.cmdline[0] == appimage:
                result.append((proc, "appimage runtime", 0))
                visited.add(proc.pid)
    return result


def parse_appimage_mounts(mountinfo_text: str) -> list[str]:
    """Return CloudStream AppImage FUSE mount points from /proc/self/mountinfo."""
    mounts: list[str] = []
    for line in mountinfo_text.splitlines():
        parts = line.split()
        if len(parts) < 5:
            continue
        mount_point = parts[4].replace("\\040", " ")
        if "/.mount_CloudS" in mount_point and mount_point not in mounts:
            mounts.append(mount_point)
    return sorted(mounts)


# --- Linux /proc adapter -------------------------------------------------------------------------


def read_text(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None


def list_all_processes() -> list[ProcBasic]:
    procs: list[ProcBasic] = []
    for entry in os.scandir("/proc"):
        if not entry.name.isdigit():
            continue
        stat_text = read_text(Path(entry.path) / "stat")
        if stat_text is None:
            continue
        parsed = parse_proc_stat(stat_text)
        if parsed is None:
            continue
        pid, comm, ppid = parsed
        raw_cmd = read_text(Path(entry.path) / "cmdline") or ""
        cmdline = [part for part in raw_cmd.split("\0") if part]
        try:
            exe = os.readlink(f"{entry.path}/exe")
        except OSError:
            exe = None
        procs.append(ProcBasic(pid=pid, ppid=ppid, name=comm, cmdline=cmdline, exe=exe))
    return procs


def find_app_pids(all_procs: list[ProcBasic], name_filter: str | None = None) -> list[int]:
    names = {name_filter} if name_filter else APP_NAMES
    matches = {p.pid for p in all_procs if p.name in names}
    by_pid = {p.pid: p for p in all_procs}
    # Keep top-level matches (exclude a child that happens to share the same comm).
    return sorted(pid for pid in matches if by_pid[pid].ppid not in matches)


def read_appimage_env(pid: int) -> str | None:
    raw = read_text(Path(f"/proc/{pid}/environ"))
    if not raw:
        return None
    for item in raw.split("\0"):
        if item.startswith("APPIMAGE="):
            value = item[len("APPIMAGE=") :]
            return value or None
    return None


def read_process_memory(pid: int) -> tuple[Rollup | None, str | None]:
    path = Path(f"/proc/{pid}/smaps_rollup")
    try:
        return parse_smaps_rollup(path.read_text(encoding="utf-8", errors="replace")), None
    except PermissionError:
        return None, "access denied"
    except FileNotFoundError:
        return None, "exited"
    except OSError as exc:
        return None, exc.strerror or str(exc)


def read_process_gpu(pid: int) -> tuple[int | None, dict[str, int], str | None]:
    fdinfo_dir = Path(f"/proc/{pid}/fdinfo")
    try:
        entries = list(os.scandir(fdinfo_dir))
    except PermissionError:
        return None, {}, "access denied"
    except FileNotFoundError:
        return None, {}, "exited"
    except OSError as exc:
        return None, {}, exc.strerror or str(exc)

    clients: list[GpuClient] = []
    for entry in entries:
        text = read_text(Path(entry.path))
        if text and "drm-driver:" in text:
            client = parse_drm_fdinfo(text)
            if client is not None:
                clients.append(client)
    deduped = dedupe_gpu_clients(clients)
    totals: dict[str, int] = {}
    for client in deduped:
        for region, size in client.regions.items():
            totals[region] = totals.get(region, 0) + size
    return (sum(totals.values()) if totals else 0), totals, None


def detect_mounts(all_procs: list[ProcBasic], runtime_pids: set[int]) -> list[MountStatus]:
    mountinfo = read_text(Path("/proc/self/mountinfo")) or ""
    mounts = parse_appimage_mounts(mountinfo)
    if not mounts:
        return []
    in_use: set[str] = set()
    for proc in all_procs:
        if proc.pid in runtime_pids:
            continue
        if proc.exe:
            for mp in mounts:
                if proc.exe.startswith(mp + "/") or proc.exe == mp:
                    in_use.add(mp)
        if len(in_use) == len(mounts):
            break
    return [MountStatus(mount_point=mp, in_use=(mp in in_use)) for mp in mounts]


def sample_app(app_pid: int, include_regions: bool = False) -> AppSnapshot | None:
    all_procs = list_all_processes()
    if not any(p.pid == app_pid for p in all_procs):
        return None
    appimage = read_appimage_env(app_pid)
    tree = classify_tree(all_procs, app_pid, appimage)
    runtime_pids = {proc.pid for proc, role, _ in tree if role == "appimage runtime"}
    snaps: list[ProcSnapshot] = []
    for proc, role, depth in tree:
        mem, mem_err = read_process_memory(proc.pid)
        gpu_total, gpu_regions, gpu_err = read_process_gpu(proc.pid)
        regions: list[RegionGroup] | None = None
        if include_regions and mem is not None:
            smaps = read_text(Path(f"/proc/{proc.pid}/smaps"))
            if smaps is not None:
                regions = parse_smaps_regions(smaps, proc.exe)
        snaps.append(
            ProcSnapshot(
                pid=proc.pid,
                ppid=proc.ppid,
                name=proc.name,
                role=role,
                depth=depth,
                memory=mem,
                memory_error=mem_err,
                gpu_bytes=gpu_total if gpu_err is None else None,
                gpu_regions=gpu_regions,
                gpu_error=gpu_err,
                regions=regions,
            )
        )
    mounts = detect_mounts(all_procs, runtime_pids)
    return AppSnapshot(
        taken_at_ms=int(time.time() * 1000),
        app_pid=app_pid,
        appimage=appimage,
        processes=snaps,
        mounts=mounts,
    )


# --- Formatting (human & AI JSON) ----------------------------------------------------------------


def human_bytes(value: int) -> str:
    sign = "-" if value < 0 else ""
    amount = abs(value)
    if amount >= 1024 * 1024 * 1024:
        return f"{sign}{amount / (1024 ** 3):.2f} GiB"
    if amount >= MIB:
        return f"{sign}{amount / MIB:.1f} MiB"
    if amount >= KIB:
        return f"{sign}{amount / KIB:.1f} KiB"
    return f"{sign}{amount} B"


def mib(value: int) -> float:
    return round(value / MIB, 2)


def snapshot_to_dict(snap: AppSnapshot) -> dict[str, Any]:
    by_role: dict[str, int] = {}
    for proc in snap.processes:
        if proc.footprint_bytes is not None:
            by_role[proc.role] = by_role.get(proc.role, 0) + proc.footprint_bytes
    return {
        "taken_at_ms": snap.taken_at_ms,
        "app_pid": snap.app_pid,
        "appimage": snap.appimage,
        "totals": {
            "footprint_bytes": snap.total_footprint_bytes,
            "footprint_mib": mib(snap.total_footprint_bytes),
            "pss_bytes": snap.total_pss_bytes,
            "pss_mib": mib(snap.total_pss_bytes),
            "swap_pss_bytes": snap.total_swap_bytes,
            "swap_pss_mib": mib(snap.total_swap_bytes),
            "gpu_bytes": snap.total_gpu_bytes,
            "gpu_mib": mib(snap.total_gpu_bytes),
            "process_count": len(snap.processes),
            "unread_count": snap.unread_count,
            "by_role_mib": {role: mib(val) for role, val in sorted(by_role.items())},
        },
        "mounts": [asdict(m) for m in snap.mounts],
        "processes": [proc_to_dict(p) for p in snap.processes],
    }


def proc_to_dict(proc: ProcSnapshot) -> dict[str, Any]:
    data: dict[str, Any] = {
        "pid": proc.pid,
        "ppid": proc.ppid,
        "name": proc.name,
        "role": proc.role,
        "depth": proc.depth,
    }
    if proc.memory is not None:
        data["footprint_bytes"] = proc.memory.footprint_bytes
        data["footprint_mib"] = mib(proc.memory.footprint_bytes)
        data["pss_bytes"] = proc.memory.pss_bytes
        data["pss_mib"] = mib(proc.memory.pss_bytes)
        data["swap_pss_bytes"] = proc.memory.swap_pss_bytes
        data["swap_pss_mib"] = mib(proc.memory.swap_pss_bytes)
        data["pss_anon_mib"] = mib(proc.memory.pss_anon_bytes)
        data["pss_file_mib"] = mib(proc.memory.pss_file_bytes)
        data["swap_exact"] = proc.memory.swap_exact
    else:
        data["memory_error"] = proc.memory_error
    if proc.gpu_error is not None:
        data["gpu_error"] = proc.gpu_error
    else:
        data["gpu_bytes"] = proc.gpu_bytes or 0
        data["gpu_mib"] = mib(proc.gpu_bytes or 0)
        if proc.gpu_regions:
            data["gpu_regions_mib"] = {k: mib(v) for k, v in sorted(proc.gpu_regions.items())}
    if proc.regions is not None:
        data["top_regions"] = [
            {
                "label": r.label,
                "kind": r.kind,
                "footprint_mib": mib(r.footprint_bytes),
                "pss_mib": mib(r.pss_bytes),
                "swap_mib": mib(r.swap_pss_bytes),
                "mappings": r.mappings,
            }
            for r in proc.regions
        ]
    return data


def format_table(
    snap: AppSnapshot,
    first_seen: dict[int, int] | None = None,
    peaks: dict[int, int] | None = None,
    peak_total: int | None = None,
    sort_mode: str = "tree",
    flags: str = "",
) -> str:
    lines: list[str] = []
    source = os.path.basename(snap.appimage) if snap.appimage else "native build"
    peak_val = max(peak_total or 0, snap.total_footprint_bytes)
    unread_note = f" | {snap.unread_count} unreadable" if snap.unread_count else ""
    lines.append(f"CloudStream Memory Monitor (pid {snap.app_pid} | {source}){flags}")
    lines.append(
        f"Total footprint: {human_bytes(snap.total_footprint_bytes)} "
        f"(PSS {human_bytes(snap.total_pss_bytes)} + Swap {human_bytes(snap.total_swap_bytes)}) | "
        f"GPU: +{human_bytes(snap.total_gpu_bytes)} | Peak: {human_bytes(peak_val)} | "
        f"{len(snap.processes)} procs{unread_note}"
    )
    if snap.mounts:
        stale = [m.mount_point for m in snap.mounts if not m.in_use]
        stale_txt = f" ({len(stale)} STALE: {', '.join(os.path.basename(s) for s in stale)})" if stale else " (0 stale)"
        lines.append(f"AppImage mounts: {len(snap.mounts)}{stale_txt}")
    lines.append("")
    lines.append(
        f"{'PROCESS [ROLE]':<38} {'PID':>7} {'FOOTPRINT':>10} {'PSS':>10} {'SWAP':>9} "
        f"{'GPU':>10} {'PEAK':>10} {'DELTA':>10}"
    )
    lines.append("-" * 110)

    procs = list(snap.processes)
    if sort_mode == "footprint":
        procs.sort(key=lambda p: p.footprint_bytes or -1, reverse=True)
    elif sort_mode == "gpu":
        procs.sort(key=lambda p: p.gpu_bytes or -1, reverse=True)

    for proc in procs:
        indent = "  " * proc.depth if sort_mode == "tree" else ""
        label = f"{indent}{proc.name} [{proc.role}]"
        if len(label) > 38:
            label = label[:37] + "…"
        if proc.memory is not None:
            fp = human_bytes(proc.memory.footprint_bytes)
            pss = human_bytes(proc.memory.pss_bytes)
            swp = human_bytes(proc.memory.swap_pss_bytes)
            pk = human_bytes(peaks.get(proc.pid, proc.memory.footprint_bytes)) if peaks else fp
            if first_seen and proc.pid in first_seen:
                diff = proc.memory.footprint_bytes - first_seen[proc.pid]
                delta = f"+{human_bytes(diff)}" if diff >= 0 else human_bytes(diff)
            else:
                delta = "+0 B"
        else:
            fp = proc.memory_error or "unreadable"
            pss, swp, pk, delta = "-", "-", "-", "-"
        gpu = (
            proc.gpu_error
            if proc.gpu_error is not None
            else (human_bytes(proc.gpu_bytes) if proc.gpu_bytes else "-")
        )
        lines.append(
            f"{label:<38} {proc.pid:>7} {fp:>10} {pss:>10} {swp:>9} {gpu:>10} {pk:>10} {delta:>10}"
        )

    app_regions = next((p.regions for p in snap.processes if p.role == "app" and p.regions), None)
    if app_regions:
        lines.append("")
        lines.append(f"Top memory regions (app pid {snap.app_pid}):")
        lines.append(f"  {'MAPPING':<42} {'KIND':<13} {'PSS':>10} {'SWAP':>9} {'MAPS':>5}")
        for reg in app_regions:
            lbl = reg.label if len(reg.label) <= 42 else reg.label[:41] + "…"
            lines.append(
                f"  {lbl:<42} {reg.kind:<13} {human_bytes(reg.pss_bytes):>10} "
                f"{human_bytes(reg.swap_pss_bytes):>9} {reg.mappings:>5}"
            )
    return "\n".join(lines)


# --- Live terminal loop & CLI --------------------------------------------------------------------


def resolve_target_pid(explicit_pid: int | None, name: str | None) -> tuple[int | None, str | None]:
    all_procs = list_all_processes()
    if explicit_pid is not None:
        if any(p.pid == explicit_pid for p in all_procs):
            return explicit_pid, None
        return None, f"process {explicit_pid} is not running"
    found = find_app_pids(all_procs, name)
    if not found:
        target = name or "cloudstream"
        return None, f"no running '{target}' process found (start CloudStream or pass --pid PID)"
    if len(found) > 1:
        return None, f"multiple processes found: {found} (pass --pid PID)"
    return found[0], None


def run_record(pid: int, out_path: Path, duration_s: float, interval_s: float, regions: bool) -> int:
    end = time.monotonic() + duration_s
    peak_total = 0
    peak_gpu = 0
    samples = 0
    last_snap: AppSnapshot | None = None
    with out_path.open("w", encoding="utf-8") as fh:
        while True:
            snap = sample_app(pid, include_regions=regions)
            if snap is None:
                break
            last_snap = snap
            samples += 1
            peak_total = max(peak_total, snap.total_footprint_bytes)
            peak_gpu = max(peak_gpu, snap.total_gpu_bytes)
            fh.write(json.dumps(snapshot_to_dict(snap), separators=(",", ":")) + "\n")
            fh.flush()
            if time.monotonic() >= end:
                break
            time.sleep(interval_s)
    summary = {
        "file": str(out_path),
        "samples": samples,
        "peak_footprint_mib": mib(peak_total),
        "peak_gpu_mib": mib(peak_gpu),
        "final_footprint_mib": mib(last_snap.total_footprint_bytes) if last_snap else None,
    }
    print(json.dumps(summary))
    return 0


def run_live(explicit_pid: int | None, name: str | None, interval_s: float, regions: bool) -> int:
    import termios
    import tty

    fd = sys.stdin.fileno()
    interactive = sys.stdin.isatty() and sys.stdout.isatty()
    old_tty = termios.tcgetattr(fd) if interactive else None
    sort_modes = ("tree", "footprint", "gpu")
    sort_idx = 0
    frozen = False
    show_regions = regions
    first_seen: dict[int, int] = {}
    peaks: dict[int, int] = {}
    peak_total = 0
    shown_snap: AppSnapshot | None = None

    try:
        if interactive:
            tty.setcbreak(fd)
            sys.stdout.write("\x1b[?1049h\x1b[?25l")
            sys.stdout.flush()
        while True:
            pid, err = resolve_target_pid(explicit_pid, name)
            snap = sample_app(pid, include_regions=show_regions) if pid is not None else None
            if snap is not None:
                peak_total = max(peak_total, snap.total_footprint_bytes)
                for p in snap.processes:
                    if p.footprint_bytes is not None:
                        first_seen.setdefault(p.pid, p.footprint_bytes)
                        peaks[p.pid] = max(peaks.get(p.pid, 0), p.footprint_bytes)
                if not frozen:
                    shown_snap = snap
            cols, rows = shutil.get_terminal_size((120, 40))
            flags = ""
            if frozen:
                flags += " [FROZEN]"
            if sort_modes[sort_idx] != "tree":
                flags += f" [sort: {sort_modes[sort_idx]}]"
            body = (
                format_table(shown_snap, first_seen, peaks, peak_total, sort_modes[sort_idx], flags)
                if shown_snap is not None
                else f"Waiting for CloudStream... ({err or 'not running'})"
            )
            footer = "Keys: q quit | f freeze | r regions | s sort | c reset peaks  (GPU is outside RAM footprint)"
            lines = body.splitlines()[: max(1, rows - 2)]
            screen = "\n".join(line[:cols] for line in lines) + "\n\n" + footer[:cols]
            sys.stdout.write("\x1b[H\x1b[2J" + screen)
            sys.stdout.flush()

            deadline = time.monotonic() + interval_s
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    break
                if interactive and select.select([sys.stdin], [], [], min(remaining, 0.1))[0]:
                    ch = sys.stdin.read(1).lower()
                    if ch == "q":
                        return 0
                    if ch == "f":
                        frozen = not frozen
                        break
                    if ch == "r":
                        show_regions = not show_regions
                        break
                    if ch == "s":
                        sort_idx = (sort_idx + 1) % len(sort_modes)
                        break
                    if ch == "c":
                        first_seen.clear()
                        peaks.clear()
                        peak_total = 0
                        break
                else:
                    time.sleep(min(remaining, 0.1))
    except KeyboardInterrupt:
        return 0
    finally:
        if interactive and old_tty is not None:
            termios.tcsetattr(fd, termios.TCSADRAIN, old_tty)
            sys.stdout.write("\x1b[?25h\x1b[?1049l")
            sys.stdout.flush()


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Simple external memory monitor for CloudStream (zero app changes)."
    )
    parser.add_argument("--pid", type=int, default=None, help="Watch a specific process PID")
    parser.add_argument("--name", default=None, help="Watch a process by name (default: cloudstream)")
    parser.add_argument("--once", action="store_true", help="Print one human-readable snapshot and exit")
    parser.add_argument("--json", action="store_true", help="Print one compact JSON snapshot and exit (fast AI read)")
    parser.add_argument("--regions", action="store_true", help="Include top /proc/<pid>/smaps regions")
    parser.add_argument("--record", type=Path, default=None, help="Write JSONL snapshots to FILE")
    parser.add_argument("--duration", type=float, default=60.0, help="Recording duration in seconds (default: 60)")
    parser.add_argument("--interval", type=int, default=1000, help="Sample interval in ms (default: 1000, min: 200)")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    if sys.platform != "linux":
        print("memwatch.py reads Linux /proc directly; on Windows use scripts/measure_memory.py.", file=sys.stderr)
        return 2
    interval_s = max(args.interval, 200) / 1000.0
    if args.once or args.json or args.record is not None:
        pid, err = resolve_target_pid(args.pid, args.name)
        if pid is None:
            if args.json:
                print(json.dumps({"error": err}))
            else:
                print(f"error: {err}", file=sys.stderr)
            return 1
        if args.record is not None:
            return run_record(pid, args.record, max(args.duration, 0.0), interval_s, args.regions)
        snap = sample_app(pid, include_regions=args.regions)
        if snap is None:
            print(json.dumps({"error": f"process {pid} exited"}) if args.json else f"error: process {pid} exited")
            return 1
        if args.json:
            print(json.dumps(snapshot_to_dict(snap), separators=(",", ":")))
        else:
            print(format_table(snap))
        return 0
    return run_live(args.pid, args.name, interval_s, args.regions)


if __name__ == "__main__":
    sys.exit(main())
