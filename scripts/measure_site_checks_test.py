"""Unit tests for the parts of scripts/measure_site_checks.py that need no Windows."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure_site_checks as msc  # noqa: E402


class MeasureSiteChecksTests(unittest.TestCase):
    def test_tree_of_takes_every_process_under_the_helper_and_no_other(self) -> None:
        processes = [(1, 0), (10, 1), (11, 10), (12, 11), (20, 1), (21, 20)]
        self.assertEqual(msc.tree_of(10, processes), {10, 11, 12})
        self.assertEqual(msc.tree_of(99, processes), {99})

    def test_tree_of_ends_when_a_reused_number_makes_a_circle(self) -> None:
        self.assertEqual(msc.tree_of(1, [(1, 2), (2, 1)]), {1, 2})

    def test_summary_gives_the_middle_lowest_and_highest_value(self) -> None:
        runs = [{"cost": 3.0}, {"cost": 1.004}, {"cost": 9.0}]
        self.assertEqual(msc.summary(runs), {"cost": (3.0, 1.0, 9.0)})


if __name__ == "__main__":
    unittest.main()
