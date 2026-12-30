"""Tests for check_lab_plan.py: the order of the runs, what the helper's log says, and what results mean."""

import unittest

from check_lab_plan import (
    BROKEN, ITSELF, NO_CHECK, NO_TICK, REFUSED, SKIPPED, STUCK, TICKED, Course, Plan, Result, clean, read_sites, rows, summary, table,
)

PAGE = "2026-12-29T22:50:44Z DEBUG check: answered: 403 a challenge page, server x; asked for with: none id=r1 page={} after=0.3 s"
PRESS = "2026-12-29T22:50:49Z DEBUG check: the viewer pressed in the page, 5.0 s after it started id=r1 page=1 after=5.3 s"


def play(refuses, sites=2):
    """A whole test in which `refuses(site, version, number)` decides; the plan and the versions in their order."""
    plan, order = Plan([f"s{number}.test" for number in range(sites)]), []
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
        for kept in ("2026-12-29T22:50:44.389787Z DEBUG x", "WebView2 159.0.4402.78", PAGE.format(2)):
            self.assertEqual(clean(kept), kept)


class CourseTest(unittest.TestCase):
    def test_the_log_tells_of_pages_presses_and_refused_answers(self):
        course = Course()
        self.assertFalse(course.hear(PRESS), "there is no page yet")
        for page in (1, 2):
            self.assertTrue(course.hear(PAGE.format(page)))
            self.assertFalse(course.hear(PAGE.format(page)), "the same page, asked for again")
            self.assertTrue(course.hear(PRESS))
            self.assertFalse(course.hear(PRESS), "one answer a page")
        course.hear(PAGE.format(3))
        self.assertEqual((len(course.pages), course.presses, course.refused), (3, 2, 2))

    def test_a_page_that_comes_again_by_itself_is_no_refusal(self):
        course = Course()
        course.hear(PAGE.format(1))
        course.hear(PAGE.format(2))
        self.assertEqual((course.refused, course.passed()), (0, ITSELF))

    def test_loading_again_is_offered_until_a_new_page_comes(self):
        course = Course()
        course.hear(PAGE.format(1))
        self.assertFalse(course.hear("stands-still\ta.test\tr1\t1"), "nothing has moved")
        self.assertTrue(course.may_load_again)
        course.hear("stands-still\ta.test\tr1\t0")
        self.assertFalse(course.may_load_again)
        course.hear("stands-still\ta.test\tr1\t1")
        course.hear(PAGE.format(2))
        self.assertFalse(course.may_load_again)

    def test_a_lab_helper_says_what_it_is(self):
        course = Course()
        course.hear("2026-12-29T22:50:30Z  INFO check lab: NoDark")
        self.assertEqual(course.lab, "NoDark")

    def test_the_end_of_a_run_has_its_word(self):
        course = Course()
        self.assertEqual((course.passed(), course.ran_out()[0]), (NO_CHECK, BROKEN))
        course.hear(PAGE.format(1))
        self.assertEqual((course.passed(), course.ran_out()[0]), (ITSELF, NO_TICK))
        course.hear(PRESS)
        self.assertEqual((course.passed(), course.ran_out()[0]), (TICKED, STUCK))
        self.assertEqual(course.failed("it does not accept the check in this app")[0], REFUSED)
        self.assertEqual(course.failed("something else")[0], BROKEN)


class PlanTest(unittest.TestCase):
    def test_two_sites_meet_both_versions_twice_in_a_mixed_order(self):
        plan, order = play(those())
        self.assertEqual(len(order), 8)
        self.assertEqual({run: order.count(run) for run in order}, dict.fromkeys(order, 2))
        self.assertEqual(len(set(order)), 4)
        for site in plan.sites:
            mine = [version for name, version in order if name == site]
            self.assertEqual({*mine[:2]}, {"fixed", "quiet"}, "one visit to each before the second")
            self.assertNotEqual(mine[0], mine[2], "the other one goes first the second time")
        self.assertEqual([site for site, _ in order], [*plan.sites] * 4)

    def test_dark_pages_are_only_tried_when_the_fixed_program_was_not_let_in(self):
        plan, order = play(those("quiet"))
        self.assertEqual(len(order), 8)
        self.assertIn("works", plan.verdict().sentence)
        self.assertIn("has to start on the card", plan.verdict().more)
        plan, _ = play(lambda _site, version, number: version == "quiet" and number > 4)
        self.assertIn("safer", plan.verdict().more)
        plan, order = play(those("fixed", "quiet"))
        self.assertEqual([version for _, version in order[8:]], ["no-dark"] * 4)
        self.assertIn("still do not", plan.verdict().sentence)
        self.assertIn("dark pages: let in on 4 of 4", plan.verdict().more)
        self.assertNotIn("has to start", plan.verdict().more, "the fixed program was refused on the card as well")

    def test_one_refused_visit_is_said(self):
        plan, order = play(lambda _site, version, number: version == "fixed" and number > 5)
        self.assertEqual(len(order), 12)
        self.assertIn("some visits", plan.verdict().sentence)

    def test_both_ways_that_work_are_said(self):
        plan, _ = play(those())
        self.assertIn("every time", plan.verdict().sentence)
        self.assertIn("as well, on 4 of 4 visits", plan.verdict().more)

    def test_visits_without_a_check_prove_nothing(self):
        plan, order = play(lambda *_: NO_CHECK)
        self.assertEqual(len(order), 8)
        self.assertIn("No answer", plan.verdict().sentence)

    def test_a_test_that_was_stopped_claims_nothing(self):
        plan = Plan(["a.test", "b.test"])
        plan.next()
        plan.add(Result("a.test", "fixed", TICKED))
        self.assertIn("stopped", plan.verdict(is_stopped=True).sentence)
        self.assertEqual(plan.progress(), (2, 8))
        plan, _ = play(those())
        self.assertIn("works", plan.verdict(is_stopped=True).sentence, "it was at its end")


class TableTest(unittest.TestCase):
    def test_a_table_has_a_line_for_each_run(self):
        results = [Result("a.test", "fixed", TICKED, 1, 1, 0, 3.4), Result("a.test", "quiet", NO_TICK, 0, 2, 0, 40.0, note="not known"),
                   Result("a.test", "quiet", SKIPPED)]
        self.assertEqual(rows(results)[1][-1], "no tick, not known")
        self.assertEqual([line[1:] for line in summary(results)], [(1, 1, 0, 0), (2, 0, 1, 1)])
        self.assertEqual(table(("A", "Bee"), [("long", 1)]), "A     Bee\nlong  1")


if __name__ == "__main__":
    unittest.main()
