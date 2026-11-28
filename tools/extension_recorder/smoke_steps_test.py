"""Tests of smoke_steps: the viewer's path through one provider, against a scripted sidecar and a
scripted reply checker (no process, no network)."""

import unittest

import smoke_steps
from failure_kind import APP, CLOUDFLARE, EMPTY, SITE, TIMEOUT
from smoke_steps import StepContext, run_provider

PROVIDER = {"name": "ArabicSiteA", "hasMainPage": True,
            "mainPage": [{"name": "Films", "data": "films", "horizontalImages": False},
                         {"name": "Series", "data": "series"}, {"name": "Third", "data": "never asked"}]}
HOME = {"items": [{"name": "Films", "list": [{"name": "The Film", "url": "https://ak.test/film/1"}]}], "hasNext": False}
SEARCH = {"items": [{"name": "Found", "url": "https://ak.test/found/2"}], "hasNext": False}
LINK = {"source": "Host", "name": "Host", "url": "https://cdn.test/v.m3u8", "quality": 720, "type": "M3U8"}


class FakeSidecar:
    """Answers each method with the scripted reply (a dict, a list of dicts in turn, or an exception)."""

    def __init__(self, **replies):
        self.replies = {"main_page": {"result": HOME}, "search": {"result": SEARCH},
                        "load": {"result": {"name": "Found", "url": "u", "episodes": []}},
                        "start_link_search": {"result": "search-1"},
                        "poll_link_search": {"result": {"links": [LINK], "done": True, "nextLink": 1}},
                        "cancel_link_search": {"result": None}, **replies}
        self.calls: list[tuple[str, dict]] = []

    def call(self, method, params, timeout):
        self.calls.append((method, params))
        reply = self.replies[method]
        if isinstance(reply, list):
            reply = reply.pop(0) if len(reply) > 1 else reply[0]
        if isinstance(reply, Exception):
            raise reply
        return reply, "stderr of " + method

    def asked(self, method):
        return [params for name, params in self.calls if name == method]


class FakeChecker:
    def __init__(self, unreadable=(), working=True):
        self.unreadable, self.working = set(unreadable), working

    def decode(self, method, result):
        if method in self.unreadable:
            return {"ok": False, "reason": "invalid type: integer, expected a string"}
        summary = {"found": result is not None, "episodes": 0, "playData": "play-me"} if method == "load" else {}
        return {"ok": True, "summary": summary}

    def check(self, links, best):
        checked = [{"host": "cdn.test#ab", "quality": 720, "working": self.working,
                    "detail": "working" if self.working else "HTTP 403"}]
        return {"ok": True, "playable": len(links), "checked": checked}


def run(sidecar, checker=None, **context):
    ctx = StepContext(call=sidecar.call, checker=checker or FakeChecker(), **context)
    return {step["step"]: step for step in run_provider(ctx, PROVIDER)}


class StepSequenceTest(unittest.TestCase):
    def test_run_provider_working_plugin_returns_every_step_ok(self):
        sidecar = FakeSidecar()
        steps = run(sidecar)
        self.assertEqual([steps[name]["status"] for name in smoke_steps.STEPS], ["ok"] * 5)
        self.assertEqual(len(sidecar.asked("main_page")), 2, "two home rows, like the Home tab")
        self.assertEqual(sidecar.asked("search")[0]["query"], "The Film", "a title the home page showed")
        self.assertEqual(sidecar.asked("load")[0]["url"], "https://ak.test/found/2")
        self.assertEqual(sidecar.asked("start_link_search")[0]["data"], "play-me", "what the app would play")
        self.assertEqual(sidecar.asked("cancel_link_search"), [{"id": "search-1"}])

    def test_run_provider_unreadable_reply_returns_app_and_skips_the_rest(self):
        steps = run(FakeSidecar(), FakeChecker(unreadable={"load"}))
        self.assertEqual((steps["details"]["status"], steps["details"]["kind"]), ("failed", APP))
        self.assertIn("cannot read the load reply", steps["details"]["detail"])
        self.assertEqual([steps[name]["status"] for name in ("links", "playable")], ["skipped", "skipped"])

    def test_run_provider_broken_home_still_searches(self):
        sidecar = FakeSidecar(main_page={"error": {"type": "UnknownHostException", "message": "ak.test"}})
        steps = run(sidecar)
        self.assertEqual((steps["home"]["status"], steps["home"]["kind"]), ("failed", SITE))
        self.assertEqual(steps["search"]["status"], "ok")
        self.assertEqual(sidecar.asked("search")[0]["query"], "love", "the fallback words")

    def test_run_provider_no_results_anywhere_returns_empty_and_skips(self):
        nothing = {"result": {"items": [], "hasNext": False}}
        steps = run(FakeSidecar(main_page=nothing, search=nothing), queries=["x"])
        self.assertEqual((steps["search"]["status"], steps["search"]["kind"]), ("failed", EMPTY))
        self.assertEqual(steps["details"]["status"], "skipped")

    def test_run_provider_cloudflare_challenge_returns_cloudflare(self):
        hosts = [["ak.test"]]
        error = {"error": {"type": "IOException", "message": "something went wrong"}}
        steps = run(FakeSidecar(main_page=error), cloudflare_hosts=lambda: hosts.pop() if hosts else [])
        self.assertEqual(steps["home"]["kind"], CLOUDFLARE)

    def test_run_provider_sidecar_timeout_returns_timeout(self):
        steps = run(FakeSidecar(load=TimeoutError("Call load timed out after 60s")))
        self.assertEqual((steps["details"]["status"], steps["details"]["kind"]), ("failed", TIMEOUT))

    def test_run_provider_sidecar_crash_returns_app(self):
        steps = run(FakeSidecar(search=RuntimeError("Failed to write to sidecar stdin")))
        self.assertEqual(steps["search"]["kind"], APP)

    def test_run_provider_no_stream_plays_returns_site(self):
        steps = run(FakeSidecar(), FakeChecker(working=False))
        self.assertEqual((steps["playable"]["status"], steps["playable"]["kind"]), ("failed", SITE))
        self.assertIn("HTTP 403", steps["playable"]["detail"])


class EmptyAnswerTest(unittest.TestCase):
    """Plugins catch their own errors and answer with nothing; the stderr of the step says why."""
    NOTHING = {"result": {"items": [], "hasNext": False}}

    def stderr_sidecar(self, stderr_by_method):
        sidecar = FakeSidecar(main_page=self.NOTHING, search=self.NOTHING)
        plain = sidecar.call

        def call(method, params, timeout):
            reply, _ = plain(method, params, timeout)
            return reply, stderr_by_method.get(method, "")
        sidecar.call = call
        return sidecar

    def test_empty_home_after_a_swallowed_cloudflare_challenge_returns_cloudflare(self):
        hosts = [["fasel.test"]]
        steps = run(self.stderr_sidecar({}), queries=["x"], cloudflare_hosts=lambda: hosts.pop() if hosts else [])
        self.assertEqual((steps["home"]["status"], steps["home"]["kind"]), ("failed", CLOUDFLARE))
        self.assertEqual(steps["search"]["kind"], EMPTY, "the challenge belonged to the home step only")

    def test_empty_search_with_a_stub_gap_in_stderr_returns_app(self):
        gap = "java.lang.NoClassDefFoundError: com/lagradost/cloudstream3/syncproviders/providers/OpenSubtitlesApi"
        steps = run(self.stderr_sidecar({"search": gap}), queries=["x"])
        self.assertEqual(steps["search"]["kind"], APP)
        self.assertIn("OpenSubtitlesApi", steps["search"]["detail"])
        self.assertIn("NoClassDefFoundError", steps["search"]["signature"])

    def test_empty_home_with_a_network_error_in_stderr_returns_site(self):
        noise = "Exception in NiceHttp: java.net.SocketTimeoutException Connect timed out"
        steps = run(self.stderr_sidecar({"main_page": noise}), queries=["x"])
        self.assertEqual(steps["home"]["kind"], SITE)

    def test_empty_without_any_hint_stays_empty(self):
        steps = run(self.stderr_sidecar({}), queries=["x"])
        self.assertEqual(steps["home"]["kind"], EMPTY)


class LinkSearchTest(unittest.TestCase):
    def test_links_step_polls_until_done_from_the_cursor(self):
        polls = [{"result": {"links": [LINK], "done": False, "nextLink": 1}},
                 {"result": {"links": [LINK], "done": True, "nextLink": 2}}]
        sidecar = FakeSidecar(poll_link_search=polls)
        steps = run(sidecar)
        self.assertEqual(steps["links"]["detail"], "2 links")
        self.assertEqual([p["fromLink"] for p in sidecar.asked("poll_link_search")], [0, 1])

    def test_links_step_search_never_done_stops_at_the_cap_and_cancels(self):
        endless = {"result": {"links": [], "done": False, "nextLink": 0}}
        now = [0.0]

        def clock():
            now[0] += 50.0
            return now[0]
        sidecar = FakeSidecar(poll_link_search=endless)
        steps = run(sidecar, clock=clock)
        self.assertEqual((steps["links"]["status"], steps["links"]["kind"]), ("failed", EMPTY))
        self.assertLessEqual(len(sidecar.asked("poll_link_search")), 3)
        self.assertEqual(len(sidecar.asked("cancel_link_search")), 1, "the search is always cancelled")

    def test_links_step_failure_text_is_classified(self):
        failing = {"result": {"links": [], "done": True, "failure": "SocketTimeoutException: timeout"}}
        steps = run(FakeSidecar(poll_link_search=failing))
        self.assertEqual(steps["links"]["kind"], SITE)


class RedactionTest(unittest.TestCase):
    def test_record_detail_with_addresses_keeps_hosts_only(self):
        entry = smoke_steps.record("links", "failed", "HTTP 403 for https://cdn.test/a/b.m3u8?token=s3cret", SITE)
        self.assertEqual(entry["detail"], "HTTP 403 for https://cdn.test/...")
        self.assertNotIn("s3cret", str(entry))


if __name__ == "__main__":
    unittest.main()
