# TwemojiFlags.ttf

`TwemojiFlags.ttf` holds only the country flags (the regional-indicator letters A-Z and the
ligatures that join two of them into a flag) of **Twemoji Mozilla** v0.7.0
(<https://github.com/mozilla/twemoji-colr/releases/tag/v0.7.0>, `Twemoji.Mozilla.ttf`,
SHA-256 `6d90152ee0d29e82fe2a87793af5aa4b7ad13e6538360889e141e81ed299ee8e`).

- Graphics: Twemoji, copyright Twitter, Inc. and other contributors, licensed under
  **CC-BY 4.0** (<https://creativecommons.org/licenses/by/4.0/>).
- Font build: Mozilla's twemoji-colr project (<https://github.com/mozilla/twemoji-colr>).

Changes made: every glyph that is not a flag was removed and the font was renamed
"CloudStream Flags", with `scripts/subset_flag_font.py` (fontTools). Rebuild:

```
python scripts/subset_flag_font.py --source Twemoji.Mozilla.ttf
```
