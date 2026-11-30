# Third-party notices

## Vulkan loader

- Vulkan loader (`scripts/vendor/vulkan/x64/vulkan-1.dll`): Copyright The Khronos Group Inc. and
  contributors, licensed under the Apache License 2.0 (`scripts/vendor/vulkan/LICENSE.txt`).
  Built from [KhronosGroup/Vulkan-Loader](https://github.com/KhronosGroup/Vulkan-Loader)
  (see `scripts/vendor/vulkan/README.md`). Shipped next to libmpv in Windows packages.

## Twemoji flags

- Flag font (`crates/ui_slint/fonts/TwemojiFlags.ttf`, built into the app for plugin language
  flags): the country flags of [Twemoji Mozilla](https://github.com/mozilla/twemoji-colr) v0.7.0.
  Twemoji graphics copyright Twitter, Inc. and other contributors, licensed under
  [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/). Cut down to the flags and renamed
  "CloudStream Flags" by `scripts/subset_flag_font.py`; details in
  `crates/ui_slint/fonts/LICENSE-Twemoji.md`.
