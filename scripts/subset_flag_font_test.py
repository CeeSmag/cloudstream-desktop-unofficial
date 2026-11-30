"""Tests of scripts/subset_flag_font.py (run: python -m unittest discover -s scripts -p "*_test.py")."""

import unittest

from subset_flag_font import (
    DEFAULT_OUTPUT,
    FAMILY_NAME,
    parse_args,
    regional_indicators,
    rename,
    subset_options_text,
)


class RegionalIndicatorsTest(unittest.TestCase):
    def test_every_letter_a_to_z_is_kept(self):
        letters = regional_indicators()
        self.assertEqual(len(letters), 26)
        self.assertEqual(letters[0], 0x1F1E6)
        self.assertEqual(letters[-1], 0x1F1FF)


class OptionsTest(unittest.TestCase):
    def test_layout_features_are_kept_for_the_flag_ligatures(self):
        self.assertIn("--layout-features=*", subset_options_text())


class ParseArgsTest(unittest.TestCase):
    def test_source_is_required_and_output_has_a_default(self):
        args = parse_args(["--source", "Twemoji.Mozilla.ttf"])
        self.assertEqual(args.source, "Twemoji.Mozilla.ttf")
        self.assertEqual(args.output, DEFAULT_OUTPUT)

    def test_missing_source_is_refused(self):
        with self.assertRaises(SystemExit):
            parse_args([])


class _Record:
    def __init__(self, name_id, string):
        self.nameID = name_id
        self.string = string


class _Font(dict):
    pass


class _NameTable:
    def __init__(self, records):
        self.names = records


class RenameTest(unittest.TestCase):
    def test_family_full_and_postscript_names_are_replaced(self):
        records = [_Record(1, "Twemoji Mozilla"), _Record(4, "Twemoji Mozilla"),
                   _Record(6, "TwemojiMozilla"), _Record(0, "Copyright")]
        font = _Font(name=_NameTable(records))
        rename(font)
        self.assertEqual([r.string for r in records],
                         [FAMILY_NAME, FAMILY_NAME, "CloudStreamFlags", "Copyright"])


if __name__ == "__main__":
    unittest.main()
