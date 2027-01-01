# Third-party notices

## Vulkan loader

- Vulkan loader (`scripts/vendor/vulkan/x64/vulkan-1.dll`): Copyright The Khronos Group Inc. and
  contributors, licensed under the Apache License 2.0 (`scripts/vendor/vulkan/LICENSE.txt`).
  Built from [KhronosGroup/Vulkan-Loader](https://github.com/KhronosGroup/Vulkan-Loader)
  (see `scripts/vendor/vulkan/README.md`). Shipped next to libmpv in Windows packages.

## Video player of the AppImage

- `usr/lib/mpv/libmpv.so.2` is [mpv](https://github.com/mpv-player/mpv) as a library with
  [FFmpeg](https://github.com/FFmpeg/FFmpeg) inside, both under the GNU General Public License (version 3 as built
  here), and [libplacebo](https://github.com/haasn/libplacebo) (LGPL 2.1 or later),
  [libass](https://github.com/libass/libass) (ISC), [dav1d](https://code.videolan.org/videolan/dav1d) (BSD
  2-Clause), [libxml2](https://gitlab.gnome.org/GNOME/libxml2) (MIT),
  [libunibreak](https://github.com/adah1972/libunibreak) (zlib), [libdrm](https://gitlab.freedesktop.org/mesa/libdrm)
  (MIT), [libdisplay-info](https://gitlab.freedesktop.org/emersion/libdisplay-info) (MIT),
  [nv-codec-headers](https://github.com/FFmpeg/nv-codec-headers) (MIT) and OpenSSL 3 as Debian 12 ships it
  (Apache License 2.0). All unchanged. `sources.txt` beside it names the exact commit of each, `licences/` has their
  texts, and `scripts/build_libmpv.sh` is how it was built.
- `usr/lib/spare`: [libva](https://github.com/intel/libva) (MIT),
  [libxkbcommon](https://github.com/xkbcommon/libxkbcommon) (MIT) and, from
  [X.Org](https://gitlab.freedesktop.org/xorg/lib) (MIT), libXcursor, libXrender, libXfixes, libXi, libXext,
  libX11-xcb and libxcb-xkb, as Debian 12 ships them, unchanged. Each one's licence lies beside it.

## ANGLE

- ANGLE (`libEGL.dll`, `libGLESv2.dll`, shipped next to the program in Windows packages): Copyright The
  ANGLE Project Authors, BSD 3-Clause License
  ([text](https://chromium.googlesource.com/angle/angle/+/refs/heads/main/LICENSE)). Taken unchanged from the
  official [Electron](https://github.com/electron/electron) release named in `scripts/build_release.ps1`.

## glutin

- glutin 0.32.3 (`vendor/glutin`, changed; the changes are marked `CloudStream change`): Apache License 2.0
  (`vendor/glutin/LICENSE`).

## Java

- OpenJDK 21 (`jre` in every package): GNU General Public License 2 with the Classpath Exception. Without changes
  to the code, but only with the modules the sidecar uses and without debug data:
  `scripts/sidecar_runtime.py` links it (`jlink`) out of the JDK 21 of the computer that builds the release: Eclipse
  Temurin on GitHub, the
  [Microsoft Build of OpenJDK](https://github.com/microsoft/openjdk) or another one where somebody builds it
  himself. The licences of all its parts are in `jre/legal`.

## Libraries of the sidecar

- About a hundred libraries for Kotlin, Android's interfaces, web pages, scripts, JSON, SQLite and drawing, packed
  into `sidecar/lib/main.jar` and `ui.jar`. `META-INF/licences/libraries.txt` in `main.jar` names them with their
  versions; the licences and notices that came with each are in `META-INF/licences/<library>` of either file.
- Changed: `LibraryPacker` (`sidecar/overlay/plugin-runtime`) leaves out what only debuggers read and adds the checks of
  the plugin sandbox to the classes listed in `GuardedPackages.kt`, among them some of Rhino (Mozilla Public
  License 2.0), Jackson, Gson, OkHttp and kotlin-reflect (Apache License 2.0).

## dex2jar

- One step of [dex2jar](https://github.com/ThexXTURBOXx/dex2jar) 2.4.38, rewritten to take linear time
  (`LinearRemoveLocal.java` in `sidecar/overlay/plugin-runtime`; what was changed stands in its header): Copyright
  Panxiaobo and the dex2jar contributors, Apache License 2.0.

## Online subtitles

- [TheSubtitleDB](https://thesubtitledb.org) (TSDB) answers which subtitles there are for a video and serves the
  files (`crates/online_subtitles`). This product uses the TSDB API but is not endorsed by or affiliated with TSDB.
  Settings > Audio & subtitles says so too, with the link. Nothing of it is part of the packages.

## Twemoji flags

- Flag font (`crates/ui_slint/fonts/TwemojiFlags.ttf`, built into the app for plugin language
  flags): the country flags of [Twemoji Mozilla](https://github.com/mozilla/twemoji-colr) v0.7.0.
  Twemoji graphics copyright Twitter, Inc. and other contributors, licensed under
  [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/). Cut down to the flags and renamed
  "CloudStream Flags" by `scripts/subset_flag_font.py`; details in
  `crates/ui_slint/fonts/LICENSE-Twemoji.md`.
