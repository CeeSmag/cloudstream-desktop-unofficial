"""Builds crates/ui_slint/fonts/TwemojiFlags.ttf: the country flags of Mozilla's Twemoji COLR font.

Windows' emoji font has no flags (a regional-indicator pair draws as two letters), so the app
bundles this small colour font for the plugin language labels ("🇬🇧 English").

Source: Twemoji.Mozilla.ttf of https://github.com/mozilla/twemoji-colr/releases/tag/v0.7.0
(graphics CC-BY 4.0, see crates/ui_slint/fonts/LICENSE-Twemoji.md). Needs fontTools
(`pip install fonttools`), only to run this script.

Run: python scripts/subset_flag_font.py --source Twemoji.Mozilla.ttf
"""

import argparse
import sys

REGIONAL_INDICATOR_FIRST = 0x1F1E6
REGIONAL_INDICATOR_LAST = 0x1F1FF
FAMILY_NAME = "CloudStream Flags"
DEFAULT_OUTPUT = "crates/ui_slint/fonts/TwemojiFlags.ttf"
# The name records that carry the family (1, 16), full name (4) and PostScript name (6).
FAMILY_NAME_IDS = (1, 4, 16)
POSTSCRIPT_NAME_ID = 6


def regional_indicators():
    """Every regional indicator letter; a flag is a ligature of two of them."""
    return list(range(REGIONAL_INDICATOR_FIRST, REGIONAL_INDICATOR_LAST + 1))


def subset_options_text():
    """fontTools subsetter options: keep the flag ligatures and colour layers, drop the rest."""
    return [
        "--layout-features=*",
        "--glyph-names",
        "--no-hinting",
        "--drop-tables+=DSIG",
    ]


def parse_args(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--source", required=True, help="path of Twemoji.Mozilla.ttf")
    parser.add_argument("--output", default=DEFAULT_OUTPUT, help="where to write the subset")
    return parser.parse_args(argv)


def rename(font):
    """Gives the subset its own family name so it never stands in for a system Twemoji."""
    postscript = FAMILY_NAME.replace(" ", "")
    for record in font["name"].names:
        if record.nameID in FAMILY_NAME_IDS:
            record.string = FAMILY_NAME
        elif record.nameID == POSTSCRIPT_NAME_ID:
            record.string = postscript


def build(source, output):
    from fontTools import subset  # imported here so the tests run without fontTools
    from fontTools.ttLib import TTFont

    options = subset.Options()
    options.parse_opts(subset_options_text())
    font = TTFont(source)
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(unicodes=regional_indicators())
    subsetter.subset(font)
    rename(font)
    font.save(output)


def main(argv):
    args = parse_args(argv)
    build(args.source, args.output)
    print(f"wrote {args.output}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
