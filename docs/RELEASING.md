# Releasing CloudStream RS

A release is three files, built from one tagged commit:

| File | Built by | Where |
|---|---|---|
| `CloudStream_<ver>_x64-setup.exe` | `scripts/build_release.ps1` | Windows x64 installer (NSIS) |
| `CloudStream_<ver>_x64_portable.exe` | `scripts/build_release.ps1` | Windows x64, one file, no install |
| `CloudStream-<ver>-x86_64.AppImage` / `-aarch64.AppImage` | `scripts/build_release.sh` | Linux, one per CPU type |

Product builds ship `cloudstream` from `app_shell` (Slint UI via `ui_slint`), not `desktop_tauri`.
The in-app updater (`app_updater`, wired from Settings) picks files by name (`*-setup.exe`,
`*_portable.exe`, and the `*.AppImage` whose name contains `x86_64` or `aarch64`), so keep these names.

## Signed releases (the app refuses unsigned ones)

The app installs an update only when the release carries `SHA256SUMS` (`sha256sum` of every release
file) and `SHA256SUMS.minisig` (its minisign signature), the signature is valid for the public key in
`crates/app_updater/update_signing_key.pub`, and the downloaded file's SHA-256 is the one in the list.
Otherwise it shows why and installs nothing.

The key is the owner's minisign key `D09F1A068C469C6B`. Its secret half is kept offline by the owner
and in the GitHub secrets `MINISIGN_SECRET_KEY` and `MINISIGN_PASSWORD`; it is never in the repository.
Changing the key in the file means every copy already installed rejects releases signed with the new
key: users would have to download one version by hand.

Signing is done by `scripts/sign_release.sh`: it writes `SHA256SUMS` for the `*-setup.exe`,
`*_portable.exe` and `*.AppImage` files in a folder, signs it, and checks the signature against the
app's key, so a wrong key or password fails there instead of on users' PCs. The release workflow runs
it with `--require-signature` on every tagged build and makes no draft when a secret is missing.

Before pressing **Publish**, check the draft lists `SHA256SUMS` and `SHA256SUMS.minisig` next to the
three files. To check by hand: download all of them into one folder and run
`minisign -Vm SHA256SUMS -p crates/app_updater/update_signing_key.pub` and `sha256sum -c SHA256SUMS`.

## The normal way: let GitHub build it

1. Bump the version in `Cargo.toml` (`[workspace.package]`) and refresh `Cargo.lock`
   (`cargo check -p app_shell`).
2. Run the gates (see `RULES.md` §8): `just gates` (or the equivalent cargo/python commands).
3. Commit, push to `main`, then push the tag:
   ```bash
   git tag v0.5.3 && git push origin v0.5.3
   ```
4. The **Release build** workflow (`.github/workflows/release.yml`) builds everything and creates a **draft**
   release with all the files: Windows x64 on `windows-latest`, the AppImages on native x86_64 and ARM
   runners inside Debian 12 (so they run on most distros).
5. Open the draft, check the files (including `SHA256SUMS` and `SHA256SUMS.minisig`), edit the notes and
   press **Publish**.

The tag should match the workspace version in `Cargo.toml`: the workflow does not check it, and the files are
named after that version.

To try the build without releasing, run the workflow by hand (Actions > Release build > Run workflow). The files
are then downloadable artifacts of the run, unsigned, and no release is made.

## Building by hand

Each script builds on its own OS and writes to `dist/` (or `$CS_OUT_DIR` / `-OutDir`). Both compile
`app_shell` (`cloudstream`) and `cloudflare_window` (`cloudstream-verify`).

**Windows** needs the Rust MSVC toolchain, NSIS (`makensis`; `choco install nsis`), JDK 21 and the sidecar built once:
```powershell
powershell -File scripts\setup_sidecar.ps1
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1            # installer + portable
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1 -Kind portable
```
Close a running portable exe first: Windows will not overwrite a running file.

**Linux** (Debian or Ubuntu; run once with `--install-deps` for Slint/GTK, what the video player is built with, WebKitGTK 4.1, JDK 21, Rust):
```bash
bash scripts/build_release.sh --install-deps
bash scripts/build_release.sh        # AppImage for this PC's CPU
```

**Signing hand-built files** (Linux, or Git Bash on Windows with `winget install jedisct1.minisign`): put
only this version's files in one folder, then
```bash
MINISIGN_SECRET_KEY_FILE=/path/to/cloudstream.key scripts/sign_release.sh dist
```
minisign asks for the password (or set `MINISIGN_PASSWORD`). Upload `SHA256SUMS` and `SHA256SUMS.minisig`
with the files. Without a key the script writes only `SHA256SUMS`, and the app refuses the release.
For CI-style failure when unsigned: `scripts/sign_release.sh --require-signature <folder>`.

## What every package carries

`cloudstream` (and `cloudstream-verify`), `libmpv` (DLL or `.so`), `vulkan-1.dll`, `WebView2Loader.dll` and
ANGLE's `libEGL.dll` + `libGLESv2.dll` on Windows, the extension sidecar and a Java 21 runtime, so the app runs on a clean PC.

- **`cloudstream-verify`**: Cloudflare challenge helper (`cloudflare_window`). On Windows it uses
  WebView2: the loader `WebView2Loader.dll` ships beside it (see below); the Microsoft Edge WebView2
  Runtime it starts is not shipped (preinstalled on Windows 11 and most Windows 10 PCs). When it is
  missing, the app says so after Home on every launch and offers to install it with Microsoft's own
  setup (`crates/webview_runtime`). On Linux it
  needs the system's WebKitGTK 4.1 (not bundled in the AppImage); without it, challenge sites show that
  they could not be verified.
- **`WebView2Loader.dll`** (x64, ~160 KB) comes from Microsoft's `Microsoft.Web.WebView2` NuGet package
  (`build/native/x64/WebView2Loader.dll`). Windows does not carry it, so without it the Cloudflare window
  fails with "webview2loader.dll was not found" (a dev PC may hide this when another program, such as
  PowerToys, puts a copy on `PATH`). `scripts/build_release.ps1` downloads the package once into
  `target\bundle-cache`, stops if its SHA-256 is not the pinned one or the DLL is not x64, and checks the
  DLL is in the installer payload and the portable payload. `-WebView2Loader <path>` uses another copy.
  To move to a newer package: pick the version on nuget.org, download
  `https://www.nuget.org/api/v2/package/Microsoft.Web.WebView2/<version>`, compare its SHA-512 with the
  `packageHash` of that version's catalog entry (`https://api.nuget.org/v3/registration5-semver1/microsoft.web.webview2/<version>.json`
  → `catalogEntry`), then put `(Get-FileHash <file>).Hash` and the version into `$webView2Sha256` and
  `$webView2Version` at the top of the script. The loader keeps working with newer runtimes, so a bump is
  only needed for a loader fix.
- **`vulkan-1.dll`** comes from `scripts/vendor/vulkan/x64/` (built from Khronos' open-source loader; see the README
  there). libmpv imports it and PCs without a GPU driver have none, so without it the player fails to load.
  The Windows script stops if it is missing or is not an x64 file, and it checks that the file is staged for the
  installer and present in the portable payload.
- **`libEGL.dll` and `libGLESv2.dll`** (x64, ~8.5 MB) are ANGLE: OpenGL ES on Direct3D 11. The window is drawn
  with them so that a video can be shown behind it without passing through the app (`crates/video_layer`).
  The ANGLE project publishes no Windows files, so `scripts/build_release.ps1` takes them out of the official
  Electron release on GitHub (~160 MB, downloaded once, deleted after the two files are out) and stops if its
  SHA-256 is not the pinned one. `-AngleFolder <folder>` uses other copies. Electron 43 is the last line with the
  two files; from 44 on they are part of `electron.exe`. To move to a newer one that has them: take the version
  and the SHA-256 of `electron-v<version>-win32-x64.zip` from the release's `SHASUMS256.txt`, put them into
  `$electronVersion` and `$electronSha256`, build once without `-AngleFolder` and without the copy in
  `target\bundle-cache\angle-x64`, then play a video with `scripts/measure_player.py` and look for
  "mpv presents on a surface of its own (direct video)" in its output. Without the files the app runs as
  before, only with heavier playback.
- **Linux `libmpv`** (~27 MB, about 10 MB of the AppImage) is built by `scripts/build_libmpv.sh`, which
  `build_release.sh` runs when the script or the system's OpenSSL changed. A distribution's own one cannot be
  shipped: Debian 12's needs 226 other libraries and loads on Debian 12 only. Ours has FFmpeg, libass, dav1d and
  the other parts inside one file; what it may ask the system for (C library, fonts, graphics, sound) is listed in
  the script, and on GitHub the build stops when it asks for more. It is in `usr/lib/mpv/` with `sources.txt` and
  the licences; `AppRun` points `CS_LIBMPV_PATH` at it, and if it cannot load, the app uses the system's libmpv.
  `libva` (hardware decoding) is the system's, whose version fits its driver; a copy in `usr/lib/spare/` is used
  only where there is none.
- **`usr/lib/spare/`** in the AppImage also has the nine small X11 libraries the window opens when it starts
  (`build_release.sh` lists them). When one is missing, the app ends at once on X11, for example with
  `Library libxkbcommon-x11.so could not be loaded`, and small desktops lack some. `AppRun` adds a spare only where
  the system has none of its own; `libxkbcommon` comes along with a missing `libxkbcommon-x11`, never alone.
- **Before every release, look for new versions of the player's parts**, above all FFmpeg and libxml2, which read
  what strangers send: nobody else updates them for us. Put the new tag and its commit into `SOURCES` at the top of
  `scripts/build_libmpv.sh` (`git ls-remote <url> 'refs/tags/<tag>^{}'`), build, and run
  `CS_LIBMPV_PATH=$PWD/target/bundle-cache/libmpv/libmpv.so.2 cargo test -p player_mpv -- --ignored`. Tests that
  play made-up `av://lavfi:` streams need an FFmpeg with its `lavfi` device and filters, which ours leaves out.
- **The portable exe** is a small launcher (`crates/portable_launcher`) with the whole app packed inside; on first
  run it unpacks to `%LOCALAPPDATA%\CloudStreamRs\runtime-<version>-<payload_id>` and starts `cloudstream.exe` from there. It carries the
  CloudStream icon from `crates/app_shell/icons/icon.ico`.
- **The sidecar** is built from a pinned commit of the reference desktop client plus our `sidecar/` overlay. On Linux, `scripts/build_release.sh` hashes `sidecar/` and rebuilds when stale. On Windows, `scripts/setup_sidecar.ps1` writes `.sidecar-sources.stamp` and `scripts/build_release.ps1` verifies source freshness and `CloudflareExchangeFormat.class` in `main.jar` via `scripts/sidecar_stamp.py` before staging.
- **What a plugin's process starts with** (`scripts/sidecar_runtime.py`; its head explains every step). `pack`, at the end
  of building the sidecar, makes `lib/main.jar` and `lib/ui.jar` out of the hundred libraries, with the guards of the
  plugin sandbox inside, and `lib/library-seals`, by which the program recognises them: with any library changed,
  swapped, added or missing, untrusted plugins do not load. The release scripts then link a small Java runtime (`java`)
  from a JDK 21 of the PC, no download, and prove that nothing is missing in it; `-Jdk21 <folder>` names another JDK.
  Without a JDK that has `jlink` and `jmods` they say so and ship the whole Temurin runtime, as before. On Linux, `strip`
  (binutils) then takes the debug data out of its native files, which some distributions leave in (`libjvm.so` of 690
  instead of 26 MB); the names of functions stay, for the JVM's crash reports. Without `strip` the build says so and the
  package is bigger. The runtime is linked anew in every build, so none of an older one is kept. Last comes the
  class archive (`archive`, `sidecar/classes.jsa`): Java only takes it with the very JARs and runtime it was made with,
  so nothing in `sidecar` or `jre` may be changed after it, their times included. An archive that does not fit costs
  0.5 s per plugin start and leaves a warning in the log ("the class archive is missing or does not fit").
- After an update of the libraries, `archive` may say that much of `sidecar/cs-sidecar/class-list.txt` is gone: record it
  again (`sidecar_runtime.py record`).

## Before you publish

Run the portable exe on a PC (or VM) with no GPU driver and no Vulkan SDK and play a video. If libmpv fails to
load, read `<data>\logs\cloudstream.log`.
