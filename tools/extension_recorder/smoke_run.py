"""Smoke mode: use every video plugin the way a viewer would, and say whose fault each failure is.

For each plugin: download it, load it (untrusted, like an app install) in a fresh sidecar, then
for each provider it brings run home -> search -> details -> links -> playable (`smoke_steps`).
Replies are read and streams checked by the app's own code (`reply_check` ->
tools/plugin_reply_check). A Cloudflare challenge opens the app's verify window for the person
running the check (`cloudflare_answer`, the default), or is declined at once for unattended runs
(`--cloudflare decline`, `cloudflare_watch`).
Report: replies/smoke.md and replies/smoke.json (`smoke_report`).

Limits: the recorder starts the sidecar itself, so on Windows there is no AppContainer or Job
Object around it (the app has both); the bytecode sandbox of untrusted plugins is on. Results also
depend on the network the tool runs from.
"""

import json
import os
import threading
from dataclasses import dataclass
from pathlib import Path
from queue import Empty, Queue

import cloudflare_answer
import reply_check
import smoke_report
from api_scan import PLUGINS_DIR, cache_name
from cloudflare_watch import CloudflareDecliner
from failure_kind import APP, expected_reason, load_known_regional
from http_fetch import clean_url, download_file
from sidecar_process import SidecarProcess
from smoke_steps import StepContext, call_and_read, failed, run_provider
from tool_log import (BOLD, CACHE_DIR, GREEN, RED, RESET, YELLOW, log_excessive_error, log_info, log_warn,
                      print_lock)

# Matching EXTENSION_LOAD_TIMEOUT in crates/extension_runtime/src/call_timeouts.rs (DEX conversion).
LOAD_TIMEOUT = 180.0
# Optional path to a local JSON of region-locked plugins (RULES.md §14; see `known_regional.example.json`).
KNOWN_REGIONAL = Path(os.environ["CS_RECORDER_KNOWN_REGIONAL"]) if os.environ.get("CS_RECORDER_KNOWN_REGIONAL") else None


@dataclass
class SmokeRun:
    sidecar_home: str
    jdk21: str
    workers: int
    trusted: bool
    queries: list[str]
    cloudflare: str = "window"  # "window": open the verify window; "decline": answer no at once
    compare_with: Path | None = None  # an earlier smoke.json: report what got worse or better
    regional_file: Path | None = KNOWN_REGIONAL


@dataclass
class Commands:
    """The tool commands every worker starts (built once, before the workers)."""
    reply_check: list[str]
    cloudflare_answer: str = ""
    verify_window: str = ""


@dataclass
class Worker:
    """One sidecar with its Cloudflare answer (window or decline) and its own reply checker."""
    sidecar: SidecarProcess
    cloudflare: object  # CloudflareAnswerer or CloudflareDecliner
    checker: reply_check.ReplyChecker

    def call(self, method: str, params: dict, timeout: float):
        # While the viewer solves a check this call caused, the call keeps waiting for it.
        keep_waiting = getattr(self.cloudflare, "is_checking", None)
        return self.sidecar.call(method, params, timeout=timeout, keep_waiting=keep_waiting)

    def context(self, queries: list[str]) -> StepContext:
        return StepContext(call=self.call, checker=self.checker, recent_stderr=self.sidecar.get_recent_stderr_history,
                           cloudflare_hosts=self.cloudflare.take_hosts, queries=list(queries))

    def stop(self) -> None:
        self.cloudflare.stop()
        self.checker.stop()
        self.sidecar.stop()


# Saved Cloudflare passes, shared by every worker and kept between runs: a site is solved once.
PASSES_DIR = CACHE_DIR / "cloudflare_passes"


def cloudflare_for(sidecar: SidecarProcess, commands: Commands):
    """The window answer when the commands are there, else the decline."""
    exchange = sidecar.data_dir / "cloudflare"
    if not commands.cloudflare_answer:
        return CloudflareDecliner(exchange)
    return cloudflare_answer.CloudflareAnswerer([
        commands.cloudflare_answer, "--exchange", str(exchange), "--helper", commands.verify_window,
        "--profile", str(sidecar.workspace / "cloudflare_browser"), "--passes", str(PASSES_DIR)])


def start_worker(worker_id: int, settings: SmokeRun, commands: Commands) -> Worker:
    sidecar = SidecarProcess(settings.sidecar_home, settings.jdk21, CACHE_DIR / f"smoke_{worker_id}", worker_id)
    answer = cloudflare_for(sidecar, commands)
    answer.start()
    return Worker(sidecar, answer, reply_check.ReplyChecker(commands.reply_check))


def build_commands(settings: SmokeRun) -> Commands:
    commands = Commands(reply_check=reply_check.build())
    if settings.cloudflare == "window":
        commands.verify_window = cloudflare_answer.verify_window()
        commands.cloudflare_answer = cloudflare_answer.answer_command()
        log_info("Cloudflare challenges open the app's verify window: solve them there when one appears")
    return commands


def plugin_record(listing: dict, expected: str | None) -> dict:
    return {"name": listing.get("name") or listing.get("internalName"),
            "internalName": listing.get("internalName"), "version": listing.get("version"),
            "repository": listing.get("_source_repo_name"), "expected": expected,
            "load": None, "providers": [], "challengedHosts": []}


def smoke_plugin(worker: Worker, listing: dict, settings: SmokeRun, expected: str | None) -> dict:
    """Every step of one plugin, in a sidecar of its own (restarted, so plugins never share one)."""
    result = plugin_record(listing, expected)
    destination = PLUGINS_DIR / cache_name(listing)
    try:
        download_file(clean_url(listing.get("url", "")), destination, timeout=25)
    except Exception as error:
        log_excessive_error(f"Smoke: download failed: {listing.get('internalName')}", error, {"url": listing.get("url")})
        result["load"] = failed("load", f"download failed: {error}", "site")
        return result
    worker.sidecar.restart()
    ctx = worker.context(settings.queries)
    read, failure = call_and_read(ctx, "load", "load_extension",
                                  {"path": str(worker.sidecar.stage(destination)), "trusted": settings.trusted},
                                  LOAD_TIMEOUT)
    if failure:
        result["load"] = failure
    else:
        providers = read["result"] or []
        result["load"] = {"step": "load", "status": "ok", "detail": f"{len(providers)} providers", "kind": None,
                          "signature": None}
        result["providers"] = [{"name": provider.get("name"), "steps": run_provider(ctx, provider)}
                               for provider in providers]
    result["challengedHosts"] = sorted(set(ctx.challenged_hosts))
    return result


def announce(index: int, total: int, result: dict) -> None:
    verdict = smoke_report.verdict(result)
    colour = GREEN if verdict == "works" else YELLOW if verdict != APP else RED
    with print_lock:
        print(f"  [{index:3d}/{total:3d}] {BOLD}{result['name']}{RESET} v{result['version']}: "
              f"{colour}{verdict}{RESET}", flush=True)


def work_through(worker: Worker, tasks: Queue, settings: SmokeRun, shared: dict) -> None:
    """Takes plugins off the queue until it is empty; results go into `shared` under its lock."""
    while True:
        try:
            index, listing = tasks.get_nowait()
        except Empty:
            return
        expected = expected_reason(listing, shared["regional"])
        try:
            result = smoke_plugin(worker, listing, settings, expected)
        except Exception as error:  # one plugin breaking the tool must not end the whole run
            log_excessive_error(f"Smoke run of {listing.get('internalName')} failed", error, {"plugin": listing})
            result = plugin_record(listing, expected)
            result["load"] = failed("load", f"the smoke run itself failed: {error}", APP)
        with shared["lock"]:
            shared["results"][index] = result
        announce(index + 1, shared["total"], result)


def run_smoke(plugins: list[dict], settings: SmokeRun) -> int:
    """Runs every plugin; writes the report; returns 1 when one of our bugs was found, else 0."""
    commands = build_commands(settings)
    shared = {"lock": threading.Lock(), "results": [None] * len(plugins), "total": len(plugins),
              "regional": load_known_regional(settings.regional_file)}
    tasks: Queue = Queue()
    for index, listing in enumerate(plugins):
        tasks.put((index, listing))
    workers = [start_worker(wid, settings, commands) for wid in range(1, max(1, settings.workers) + 1)]
    threads = [threading.Thread(target=work_through, args=(worker, tasks, settings, shared), daemon=True,
                                name=f"Smoke-{wid}") for wid, worker in enumerate(workers, 1)]
    try:
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
    finally:
        for worker in workers:
            worker.stop()
    results = [result for result in shared["results"] if result is not None]
    before = earlier_run(settings.compare_with)
    report = smoke_report.write(results, before=before)
    log_info(f"Smoke report: {report}")
    change = smoke_report.compare(before, results) if before is not None else None
    if change and change["worse"]:
        log_warn(f"{len(change['worse'])} plugins got worse since {settings.compare_with.name}: see the report")
    return smoke_report.exit_code(results, change)


def earlier_run(path: Path | None) -> list[dict] | None:
    """The plugins of an earlier smoke.json, or None when nothing is compared."""
    if path is None:
        return None
    return json.loads(path.read_text(encoding="utf-8"))["plugins"]
