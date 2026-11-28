"""The smoke report: replies/smoke.json (everything) and replies/smoke.md (what to read).

A plugin's verdict is `works` when every step of every provider worked, `expected` when a person
or its author said it may fail here (`known_regional.json`, listing `status: 0`), else the worst
kind among its failed steps (`failure_kind.SEVERITY`). Only `app` is ours to fix.
"""

import json
from collections import defaultdict
from datetime import datetime
from pathlib import Path

from failure_kind import APP, SEVERITY, worst
from smoke_steps import STEPS
from tool_log import REPLIES_DIR

WORKS = "works"
EXPECTED = "expected"
MARKS = {"ok": "✅", "skipped": "·"}
KIND_TEXT = {
    APP: "ours (app or sidecar)", "timeout": "no answer in time", "site": "the site or network",
    "cloudflare": "needs the app's Cloudflare check window", "empty": "answered with nothing",
}


def steps_of(result: dict) -> list[dict]:
    """Every step of a plugin: its load, then every provider's."""
    steps = [result["load"]] if result.get("load") else []
    return steps + [step for provider in result.get("providers", []) for step in provider["steps"]]


def failed_kinds(result: dict) -> list[str]:
    return [step["kind"] for step in steps_of(result) if step["status"] == "failed" and step.get("kind")]


def verdict(result: dict) -> str:
    if result.get("expected"):
        return EXPECTED
    return worst(failed_kinds(result)) or WORKS


def ours(results: list[dict]) -> list[dict]:
    """The plugins with a failure of ours (never one that is expected to fail here)."""
    return [result for result in results if verdict(result) == APP]


# Best first: a later verdict is a worse one. `expected` plugins are never compared.
RANKING = [WORKS, *reversed(SEVERITY)]


def compare(before: list[dict], after: list[dict]) -> dict[str, list[tuple[str, str, str]]]:
    """Plugins whose verdict got worse or better since `before` (the `plugins` of a saved
    smoke.json), as (name, before, after). A plugin missing from either run is not compared."""
    earlier = {saved.get("internalName"): saved.get("verdict") for saved in before}
    change: dict[str, list[tuple[str, str, str]]] = {"worse": [], "better": []}
    for result in after:
        was, now = earlier.get(result.get("internalName")), verdict(result)
        if was not in RANKING or now not in RANKING or was == now:
            continue
        side = "worse" if RANKING.index(now) > RANKING.index(was) else "better"
        change[side].append((result["name"], was, now))
    return change


def change_lines(change: dict) -> list[str]:
    lines = ["## Got worse", ""]
    lines += [f"- **{name}**: {was} -> {now}" for name, was, now in change["worse"]] or ["None."]
    lines += ["", "## Got better", ""]
    lines += [f"- **{name}**: {was} -> {now}" for name, was, now in change["better"]] or ["None."]
    return lines + [""]


def exit_code(results: list[dict], change: dict | None) -> int:
    """1 when a plugin fails because of us, or got worse since the run compared with; else 0."""
    return 1 if ours(results) or (change and change["worse"]) else 0


def counts(results: list[dict]) -> dict[str, int]:
    tally: dict[str, int] = defaultdict(int)
    for result in results:
        tally[verdict(result)] += 1
    return dict(tally)


def headline(results: list[dict]) -> str:
    tally = counts(results)
    order = [WORKS, *SEVERITY, EXPECTED]
    parts = [f"{tally[kind]} {kind}" for kind in order if tally.get(kind)]
    return f"{len(results)} plugins: " + ", ".join(parts)


def cell(result: dict, step_name: str) -> str:
    """One table cell: the step of the first provider that got furthest (load is per plugin)."""
    if step_name == "load":
        candidates = [result["load"]] if result.get("load") else []
    else:
        candidates = [step for provider in result.get("providers", []) for step in provider["steps"]
                      if step["step"] == step_name]
    if not candidates:
        return "·"
    if any(step["status"] == "ok" for step in candidates):
        return MARKS["ok"]
    failed = [step for step in candidates if step["status"] == "failed"]
    return f"❌ {failed[0]['kind']}" if failed else MARKS["skipped"]


def ours_by_signature(results: list[dict]) -> list[tuple[str, list[str]]]:
    """Our failures grouped by what failed, most plugins first."""
    groups: dict[str, set[str]] = defaultdict(set)
    for result in results:
        if result.get("expected"):
            continue
        for step in steps_of(result):
            if step["status"] == "failed" and step.get("kind") == APP:
                groups[f"{step['step']}: {step.get('signature') or step['detail'][:160]}"].add(result["name"])
    return sorted(((sign, sorted(names)) for sign, names in groups.items()), key=lambda item: (-len(item[1]), item[0]))


def markdown(results: list[dict], change: dict | None = None) -> str:
    lines = [f"# Smoke report ({datetime.now():%Y-%m-%d %H:%M})", "", f"**{headline(results)}**", ""]
    lines += change_lines(change) if change is not None else []
    lines += ["Verdicts: " + "; ".join(f"`{kind}` = {text}" for kind, text in KIND_TEXT.items())
              + "; `expected` = region-locked or marked down by its author.", "",
              "## Ours to fix", ""]
    groups = ours_by_signature(results)
    lines += [f"- **{sign}** ({len(names)}): {', '.join(names)}" for sign, names in groups] or ["None."]
    header = ["Plugin", "Verdict", "load", *STEPS, "First failure"]
    lines += ["", "## Every plugin", "", "| " + " | ".join(header) + " |", "|" + "---|" * len(header)]
    for result in sorted(results, key=lambda item: (str(item["name"]).lower())):
        first = next((step for step in steps_of(result) if step["status"] == "failed"), None)
        why = (first["detail"].splitlines() or [""])[0][:120].replace("|", "/") if first else ""
        note = f" ({result['expected']})" if result.get("expected") else ""
        row = [f"**{result['name']}** v{result['version']}", verdict(result) + note,
               *[cell(result, step) for step in ["load", *STEPS]], why]
        lines.append("| " + " | ".join(row) + " |")
    return "\n".join(lines) + "\n"


def write(results: list[dict], out_dir: Path = REPLIES_DIR, before: list[dict] | None = None) -> Path:
    """Writes smoke.json and smoke.md; with `before` (an earlier run's plugins) both say what changed."""
    out_dir.mkdir(parents=True, exist_ok=True)
    change = compare(before, results) if before is not None else None
    summary = {"generatedAt": datetime.now().isoformat(), "headline": headline(results), "counts": counts(results),
               "change": change, "plugins": [{**result, "verdict": verdict(result)} for result in results]}
    (out_dir / "smoke.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding="utf-8")
    report = out_dir / "smoke.md"
    report.write_text(markdown(results, change), encoding="utf-8")
    return report
