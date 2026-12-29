"""Tests for check_lab_plan.py: the order of the runs, what the helper's log says, and what results mean."""

import unittest

from check_lab_plan import (
    BROKEN, ITSELF, NO_BOX, NO_CHECK, REFUSED, SKIPPED, STUCK, TICKED, Course, Plan, Result, clean, read_sites, rows, summary, table,
)

OLD = ("2026-12-29T22:50:30Z DEBUG verification main response id=r1 document=DocumentId({}) status=403 challenged=true body=Html "
       "site_answered=false leaves_origin=false redirect_origin=None cookie_names=[]")
NEW = "2026-12-29T22:50:44Z DEBUG check: answered: 403 a challenge page, server x; asked for with: none id=r1 page={} after=0.3 s"
BOX = "2026-12-29T22:50:45Z DEBUG check: its box waits for a tick, 1.2 s after the page started id=r1 page=1 after=1.5 s"


def play(refuses, sites=4, is_dark=True, **more):
    """A whole test in which `refuses(site, version, number)` decides; the plan and the versions in their order."""
    plan, order = Plan([f"s{number}.test" for number in range(sites)], is_dark, **more), []
    while following := plan.next():
        site, version = following
        said = refuses(site, version, len(order))
        order.append((site, version))
        plan.add(Result(site, version, said if isinstance(said, str) else REFUSED if said else TICKED))
    return plan, order


def those(*versions):
    return lambda _site, version, _number: version in versions


class SitesTest(unittest.TestCase):
    def test_a_list_is_read_with_one_address_for_each_site(self):
        text = "\ufeff# note\n\none.test\n https://two.test/path?x=1 \nhttp://one.test/again\nftp://no.test\nhttps://me:secret@no.test\n"
        self.assertEqual(read_sites(text), {"one.test": "https://one.test", "two.test": "https://two.test/path?x=1"})

    def test_nothing_secret_stays_in_a_line(self):
        self.assertEqual(clean("passed\ta.test\tr1\t{\"cookies\": \"SECRET\"}"), "passed\ta.test\tr1")
        for line in ("at https://a.test/p?token=SECRET now", "cf_clearance=SECRET; x", "from 203.0.113.7", "from 2001:db8::7"):
            cleaned = clean(line)
            self.assertFalse(any(part in cleaned for part in ("SECRET", "203.0", "2001")), cleaned)
        for kept in ("2026-12-29T22:50:44.389787Z DEBUG x", "WebView2 159.0.4402.78", OLD.format(2)):
            self.assertEqual(clean(kept), kept)


class CourseTest(unittest.TestCase):
    def test_both_logs_tell_of_pages_and_refused_answers(self):
        for line, hears in ((OLD, False), (NEW, True)):
            course = Course(hears)
            for page in (1, 2):
                self.assertTrue(course.hear(line.format(page)))
                self.assertFalse(course.hear(line.format(page)), "the same page, asked for again")
                if hears:
                    course.hear(BOX)
                self.assertTrue(course.press())
                self.assertFalse(course.press(), "one answer a page")
            course.hear(line.format(3))
            self.assertEqual((len(course.pages), course.ticks, course.refused), (3, 2, 2))

    def test_a_page_that_comes_again_by_itself_is_no_refusal(self):
        course = Course(True)
        course.hear(NEW.format(1))
        self.assertFalse(course.press(), "its box is not there yet")
        course.hear(NEW.format(2))
        self.assertEqual((course.refused, course.passed()), (0, ITSELF))

    def test_the_end_of_a_run_has_its_word(self):
        course = Course(False)
        self.assertEqual((course.passed(), course.ran_out()[0]), (NO_CHECK, BROKEN))
        course.hear(OLD.format(1))
        self.assertEqual((course.passed(), course.ran_out()[0]), (ITSELF, NO_BOX))
        course.press()
        self.assertEqual((course.passed(), course.ran_out()[0]), (TICKED, STUCK))
        self.assertEqual(course.failed("it does not accept the check in this app")[0], REFUSED)
        self.assertEqual(course.failed("the check did not get any further")[0], NO_BOX)
        self.assertEqual(course.failed("something else")[0], BROKEN)
        course = Course(True)
        course.hear(NEW.format(1))
        course.hear(BOX)
        self.assertEqual(course.ran_out()[0], SKIPPED)


class PlanTest(unittest.TestCase):
    def test_the_pair_meets_every_site_and_neither_goes_first_everywhere(self):
        _, order = play(lambda *_: NO_CHECK, sites=6)
        self.assertEqual(len(set(order)), 12)
        firsts = [version for _, version in order[:6]]
        self.assertEqual((firsts.count("before"), firsts.count("now")), (3, 3))
        self.assertEqual([site for site, _ in order[:6]], [site for site, _ in order[6:]])

    def test_the_test_ends_once_the_old_program_is_refused_too(self):
        plan, order = play(those("before", "now"))
        self.assertEqual(len(order), 8)
        self.assertIn("not the cause", plan.verdict().sentence)
        self.assertIn("connection", plan.verdict().more)

    def test_the_change_without_which_checks_pass_is_named(self):
        for refused, words in ((("now", "seen"), "our script"), (("now", "no-script"), "starts out of sight"),
                               (("now", "seen", "no-script"), "without all of them"),
                               (("now", "seen", "no-script", "none"), "only once it is shown"),
                               (("now", "seen", "no-script", "none", "late"), "none of the things")):
            plan, order = play(those(*refused))
            self.assertIn(words, plan.verdict().sentence)
            self.assertNotIn("no-dark", [version for _, version in order])
        plan, _ = play(those("now", "seen", "no-script"), is_dark=False)
        self.assertIn("asked for in dark", plan.verdict().sentence)

    def test_other_versions_only_meet_sites_that_differed(self):
        _, order = play(lambda site, version, _: site in ("s1.test", "s3.test") and version != "before")
        self.assertEqual({site for site, _ in order[8:]}, {"s1.test", "s3.test"})

    def test_an_answer_that_does_not_come_again_proves_nothing(self):
        plan, _ = play(lambda _site, version, number: version == "now" and number < 8)
        self.assertIn("proves nothing", plan.verdict().sentence)
        plan, _ = play(lambda _site, version, number: number >= 8 or version == "now")
        self.assertIn("proves nothing", plan.verdict().sentence)

    def test_the_apps_browser_is_tried_when_both_get_in(self):
        plan, order = play(those("used"))
        self.assertEqual([version for _, version in order[8:]], ["used"] * 4 + ["now"] * 2)
        self.assertIn("kept from before is the cause", plan.verdict().sentence)
        plan, order = play(lambda site, version, _: (site, version) == ("s2.test", "used"))
        self.assertEqual(order[12:], [("s2.test", "now")] * 2, "one site is enough, and only that one is tried again")
        self.assertIn("kept from before is the cause", plan.verdict().sentence)
        plan, _ = play(lambda _site, _version, number: number >= 8)
        self.assertIn("proves nothing", plan.verdict().sentence)
        plan, order = play(those(), has_used_browser=False)
        self.assertEqual(len(order), 8)
        self.assertIn("not tried", plan.verdict().more)

    def test_a_browser_that_cannot_be_had_is_left_out(self):
        plan = Plan(["a.test"])
        for version in ("before", "now"):
            plan.next()
            plan.add(Result("a.test", version, TICKED))
        self.assertEqual(plan.next(), ("a.test", "used"))
        plan.leave_out_used()
        self.assertIsNone(plan.next())

    def test_a_test_that_was_stopped_claims_nothing(self):
        plan = Plan(["a.test", "b.test"])
        plan.next()
        plan.add(Result("a.test", "before", TICKED))
        self.assertIn("stopped", plan.verdict(is_stopped=True).sentence)
        self.assertEqual(plan.progress(), (2, 4))

    def test_runs_without_an_answer_do_not_go_on_for_ever(self):
        _, order = play(lambda _site, version, number: SKIPPED if number >= 8 else version == "now")
        self.assertLessEqual(len(order), 30)


class TableTest(unittest.TestCase):
    def test_a_table_has_a_line_for_each_run(self):
        results = [Result("a.test", "before", TICKED, 1, 1, 0, 3.4), Result("a.test", "now", NO_BOX, 0, 2, 0, 40.0, note="not known")]
        self.assertEqual(rows(results)[1][-1], "no box, not known")
        self.assertEqual([line[1:] for line in summary(results)], [(1, 1, 0, 0), (1, 0, 1, 0)])
        self.assertEqual(table(("A", "Bee"), [("long", 1)]), "A     Bee\nlong  1")


if __name__ == "__main__":
    unittest.main()
