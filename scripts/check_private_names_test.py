"""Tests for check_private_names.py (made-up names only: RULES.md section 14)."""

import tempfile
import unittest
from pathlib import Path

import check_private_names as check


class TermsTest(unittest.TestCase):
    def test_comments_blank_lines_and_repeats_are_dropped(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "names.txt"
            path.write_text("# a comment\n\nExampleTube\n  example-owner  \nExampleTube\n", encoding="utf-8")
            self.assertEqual(check.read_terms(path), ["ExampleTube", "example-owner"])

    def test_no_terms_give_no_pattern(self):
        self.assertIsNone(check.pattern_for([]))


class MatchTest(unittest.TestCase):
    pattern = check.pattern_for(["ExampleTube", "example-owner", "Sample Verse"])

    def found(self, text):
        return [term for _, term in check.find_in_text(self.pattern, text)]

    def test_whole_words_match_in_any_case(self):
        self.assertEqual(self.found("uses exampletube and EXAMPLE-OWNER/x"), ["exampletube", "EXAMPLE-OWNER"])

    def test_names_inside_longer_words_do_not_match(self):
        self.assertEqual(self.found("ExampleTubes MyExampleTube example-owner2"), [])

    def test_separators_end_a_word(self):
        self.assertEqual(self.found('"ExampleTube_10.cs3" (ExampleTube) x/example-owner/y'),
                         ["ExampleTube", "ExampleTube", "example-owner"])

    def test_names_with_spaces_match(self):
        self.assertEqual(self.found("plugin Sample Verse 2"), ["Sample Verse"])

    def test_line_numbers_are_reported(self):
        self.assertEqual(check.find_in_text(self.pattern, "a\nb ExampleTube\n"), [(2, "ExampleTube")])

    def test_the_longest_name_wins(self):
        pattern = check.pattern_for(["Tube", "Tube Hub"])
        self.assertEqual([t for _, t in check.find_in_text(pattern, "Tube Hub")], ["Tube Hub"])


class MainTest(unittest.TestCase):
    def test_without_the_names_file_there_is_nothing_to_check(self):
        with tempfile.TemporaryDirectory() as folder:
            self.assertEqual(check.main(["--names", str(Path(folder) / "missing.txt")]), 0)

    def test_an_empty_names_file_checks_nothing(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "names.txt"
            path.write_text("# only comments\n", encoding="utf-8")
            self.assertEqual(check.main(["--names", str(path)]), 0)


if __name__ == "__main__":
    unittest.main()
