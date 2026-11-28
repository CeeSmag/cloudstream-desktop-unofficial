"""The viewer's path through one provider, step by step: home -> search -> details -> links -> playable.

Every reply is read by the app's own code (`reply_check`) and every failure gets a kind
(`failure_kind`). A failed step skips the ones after it. Nothing here starts a process: the
sidecar call, the reply checker and the Cloudflare decliner come in through `StepContext`, so the
sequence is tested with fakes.
"""

import re
import time
from dataclasses import dataclass, field
from typing import Callable

import failure_kind
from failure_kind import APP, CLOUDFLARE, EMPTY

# Matching crates/extension_runtime/src/call_timeouts.rs.
PROVIDER_CALL_TIMEOUT = 60.0
# The whole link search; the app waits up to 60 s for a full search plus checks, a tool can wait longer.
LINK_SEARCH_SECONDS = 120.0
POLL_WAIT_MS = 5000
HOME_ENTRIES = 2
DEFAULT_QUERIES = ["love", "حب", "a"]
STEPS = ["home", "search", "details", "links", "playable"]


@dataclass
class StepContext:
    call: Callable  # (method, params, timeout) -> (reply, stderr); raises TimeoutError / RuntimeError
    checker: object  # .decode(method, result) and .check(links, best)
    recent_stderr: Callable[[], str] = lambda: ""
    cloudflare_hosts: Callable[[], list[str]] = lambda: []
    queries: list[str] = field(default_factory=lambda: list(DEFAULT_QUERIES))
    clock: Callable[[], float] = time.monotonic
    challenged_hosts: list[str] = field(default_factory=list)  # sites that asked for a Cloudflare check
    # What each call left behind ({"stderr", "hosts"}), in order: a step that found nothing reads
    # its own calls' notes, because plugins catch their errors and answer with nothing.
    notes: list[dict] = field(default_factory=list)


# A whole address can carry a signed token; the report keeps only the host.
ADDRESS = re.compile(r"(https?://[^/\s?#\"']+)[^\s\"']*")


def redact_addresses(text: str) -> str:
    return ADDRESS.sub(lambda found: found.group(1) + "/...", text)


def record(step: str, status: str, detail: str = "", kind: str | None = None, summary: dict | None = None) -> dict:
    detail = redact_addresses(detail)
    entry = {"step": step, "status": status, "detail": detail[:500], "kind": kind,
             "signature": failure_kind.signature(detail) if kind and kind != EMPTY else None}
    if summary is not None:
        entry["summary"] = summary
    return entry


def failed(step: str, detail: str, kind: str) -> dict:
    return record(step, "failed", detail, kind)


def call_and_read(ctx: StepContext, step: str, method: str, params: dict,
                  timeout: float = PROVIDER_CALL_TIMEOUT) -> tuple[dict | None, dict | None]:
    """(reply result and the app's summary of it, None) or (None, the failed step)."""
    try:
        reply, stderr = ctx.call(method, params, timeout)
    except TimeoutError as error:
        stderr = ctx.recent_stderr()
        return None, failed(step, f"{method}: {error}\n{stderr[-1500:]}", failure_kind.classify_timeout(stderr))
    except Exception as error:  # the sidecar died or the pipe broke: never a site's doing
        return None, failed(step, f"{method}: sidecar crashed or closed: {error}", APP)
    challenged = ctx.cloudflare_hosts()
    ctx.challenged_hosts.extend(challenged)
    ctx.notes.append({"stderr": stderr, "hosts": challenged})
    if "error" in reply:
        error = reply.get("error") or {}
        text = f"{error.get('type', 'Error')}: {error.get('message', '')}"
        kind = CLOUDFLARE if challenged else failure_kind.classify(text, stderr)
        return None, failed(step, f"{method}: {text}\n{stderr[-1500:]}", kind)
    result = reply.get("result")
    read = ctx.checker.decode(method, result)
    if not read.get("ok"):
        return None, failed(step, f"the app cannot read the {method} reply: {read.get('reason')}", APP)
    return {"result": result, "summary": read.get("summary", {})}, None


def nothing_found(ctx: StepContext, step: str, detail: str, since: int) -> dict:
    """A step that got an empty answer: a Cloudflare challenge or an exception printed during its
    calls (from `since` on) says whose fault it is; with neither it stays `empty`."""
    notes = ctx.notes[since:]
    hosts = sorted({host for note in notes for host in note["hosts"]})
    if hosts:
        return failed(step, f"{detail}; Cloudflare challenged {', '.join(hosts)}", CLOUDFLARE)
    stderr = "\n".join(note["stderr"] for note in notes)
    hint = failure_kind.hint_from_stderr(stderr)
    if hint:
        return failed(step, f"{detail}; the sidecar printed: {hint}", failure_kind.classify(hint, stderr))
    return record(step, "failed", detail, EMPTY)


def first_items(page) -> list[dict]:
    """Every title of a main page reply, row after row."""
    if not isinstance(page, dict):
        return []
    return [item for row in page.get("items") or [] for item in (row.get("list") or [])
            if isinstance(item, dict) and item.get("url")]


def home_step(ctx: StepContext, provider: dict) -> tuple[dict, list[dict]]:
    """(step, home titles). Up to two rows of the provider's main page, as the Home tab asks them."""
    entries = provider.get("mainPage") or []
    if not provider.get("hasMainPage") or not entries:
        return record("home", "skipped", "the provider has no home page"), []
    titles, failure, since = [], None, len(ctx.notes)
    for entry in entries[:HOME_ENTRIES]:
        params = {"provider": provider["name"], "page": 1, "name": entry.get("name", ""),
                  "data": entry.get("data", ""), "horizontal": bool(entry.get("horizontalImages"))}
        read, failure_here = call_and_read(ctx, "home", "main_page", params)
        failure = failure or failure_here
        titles.extend(first_items(read["result"]) if read else [])
    if titles:
        return record("home", "ok", f"{len(titles)} titles"), titles
    return (failure or nothing_found(ctx, "home", "the home page has no titles", since)), []


def search_step(ctx: StepContext, provider: dict, home_titles: list[dict]) -> tuple[dict, list[dict]]:
    """(step, results). Searches a title the home page showed, else the fallback words."""
    queries = [home_titles[0]["name"][:40]] if home_titles and home_titles[0].get("name") else []
    queries += ctx.queries
    failure, since = None, len(ctx.notes)
    for query in queries:
        read, failure_here = call_and_read(ctx, "search", "search", {"provider": provider["name"],
                                                                      "query": query, "page": 1})
        failure = failure or failure_here
        items = [item for item in ((read or {}).get("result") or {}).get("items") or [] if item.get("url")]
        if items:
            return record("search", "ok", f"{len(items)} results for {query!r}"), items
    return (failure or nothing_found(ctx, "search", f"no results for {queries!r}", since)), []


def details_step(ctx: StepContext, provider: dict, title: dict) -> tuple[dict, str | None]:
    """(step, what the app would play)."""
    since = len(ctx.notes)
    read, failure = call_and_read(ctx, "details", "load", {"provider": provider["name"], "url": title["url"]})
    if failure:
        return failure, None
    summary = read["summary"]
    if not summary.get("found"):
        return nothing_found(ctx, "details", f"no details for {title.get('name')!r}", since), None
    return record("details", "ok", f"{title.get('name')!r}, {summary.get('episodes', 0)} episodes"), \
        summary.get("playData")


def poll_links(ctx: StepContext, search_id: str) -> tuple[list[dict], str, dict | None]:
    """(links, the search's failure text, failed step) until the search is done or its time is up."""
    links, failure_text, cursor = [], "", {"fromLink": 0, "fromSubtitle": 0}
    deadline = ctx.clock() + LINK_SEARCH_SECONDS
    while ctx.clock() < deadline:
        params = {"id": search_id, **cursor, "waitMs": POLL_WAIT_MS}
        read, failure = call_and_read(ctx, "links", "poll_link_search", params,
                                      POLL_WAIT_MS / 1000 + PROVIDER_CALL_TIMEOUT)
        if failure:
            return links, failure_text, failure
        update = read["result"] or {}
        links.extend(update.get("links") or [])
        failure_text = update.get("failure") or failure_text
        cursor = {"fromLink": update.get("nextLink", 0), "fromSubtitle": update.get("nextSubtitle", 0)}
        if update.get("done"):
            break
    return links, failure_text, None


def links_step(ctx: StepContext, provider: dict, play_data: str) -> tuple[dict, list[dict]]:
    """(step, links found). The app's streaming link search, polled as the app polls it."""
    since = len(ctx.notes)
    read, failure = call_and_read(ctx, "links", "start_link_search", {"provider": provider["name"],
                                                                       "data": play_data})
    if failure:
        return failure, []
    search_id = read["result"]
    try:
        links, failure_text, failure = poll_links(ctx, search_id)
    finally:
        # Only frees the sidecar's search; a failed cancel changes no result, and the sidecar
        # ends a search anyway when its plugin is unloaded, so its answer is not used.
        call_and_read(ctx, "links", "cancel_link_search", {"id": search_id})
    if failure:
        return failure, []
    if links:
        return record("links", "ok", f"{len(links)} links"), links
    if failure_text:
        return failed("links", failure_text, failure_kind.classify(failure_text)), []
    return nothing_found(ctx, "links", "the search found no links", since), []


def playable_step(ctx: StepContext, links: list[dict]) -> dict:
    """Whether the app would find one of the best links playable (its own stream check)."""
    answer = ctx.checker.check(links, 3)
    if not answer.get("ok"):
        return failed("playable", f"the app cannot read the links: {answer.get('reason')}", APP)
    checked = answer.get("checked") or []
    working = [link for link in checked if link.get("working")]
    if working:
        return record("playable", "ok", f"{len(working)} of the best {len(checked)} links play "
                                        f"({working[0].get('host')}, {working[0].get('quality')}p)")
    if not checked:
        return failed("playable", f"none of the {len(links)} links is a kind the player opens", EMPTY)
    reasons = "; ".join(sorted({str(link.get("detail")) for link in checked}))
    return failed("playable", f"no stream answered like a video: {reasons}", failure_kind.SITE)


def run_provider(ctx: StepContext, provider: dict) -> list[dict]:
    """Every step for one provider; after a failure the rest are skipped."""
    # A broken home page does not stop the viewer from searching, so neither does it here.
    home, home_titles = home_step(ctx, provider)
    steps = [home]
    search, results = search_step(ctx, provider, home_titles)
    steps.append(search)
    candidates = results or home_titles
    if not candidates:
        return steps + skipped_after("search")
    details, play_data = details_step(ctx, provider, candidates[0])
    steps.append(details)
    if not play_data:
        return steps + skipped_after("details")
    links_record, links = links_step(ctx, provider, play_data)
    steps.append(links_record)
    if not links:
        return steps + skipped_after("links")
    return steps + [playable_step(ctx, links)]


def skipped_after(step: str) -> list[dict]:
    return [record(later, "skipped", f"{step} did not succeed") for later in STEPS[STEPS.index(step) + 1:]]
