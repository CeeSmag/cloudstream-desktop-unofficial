# CloudStream RS

> **Note:** This is a hobby project. It is under active development and may contain bugs. Use it at your own risk.

[![CI](https://github.com/CeeSmag/cloudstream-desktop-unofficial/actions/workflows/ci.yml/badge.svg)](https://github.com/CeeSmag/cloudstream-desktop-unofficial/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Latest Pre-release](https://img.shields.io/github/v/release/CeeSmag/cloudstream-desktop-unofficial?include_prereleases&label=pre-release)](https://github.com/CeeSmag/cloudstream-desktop-unofficial/releases)

A desktop app for watching shows and movies through **plugins** you choose. It is a rewrite of [CloudStream](https://github.com/recloudstream/cloudstream) for Windows and Linux. Product builds ship the `cloudstream` binary from `app_shell` with a native **Slint** UI (`ui_slint`) and libmpv playback — no WebView / Tauri chrome.

**This project focuses on being lightweight and optimized**, with older and low-end PCs in mind.

<p align="center">
  <img src="docs/images/home.jpg" alt="Home: a featured title and the row of titles to continue watching" width="800">
</p>

<table align="center">
  <tr>
    <td width="50%"><img src="docs/images/title-page.jpg" alt="A title's page with its seasons, episodes and a Resume button"></td>
    <td width="50%"><img src="docs/images/player.jpg" alt="The player with a subtitle and its controls"></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/library.jpg" alt="Library: saved titles"></td>
    <td width="50%"><img src="docs/images/player-sources.jpg" alt="The player's Sources menu with checked sources"></td>
  </tr>
</table>

<p align="center"><sub>Every title, poster, plugin and repository in these pictures is made up. The app comes with none.</sub></p>

---

> **Disclaimer**  
> This is an independent, unofficial community project. It is **not** affiliated with, endorsed by, or maintained by the official CloudStream team.  
>  
> CloudStream RS does **not** host, scrape, bundle, or distribute media files or copyrighted material. You add your own plugin repositories. Plugins and repositories are made by other people — only add ones you trust.

---

## Lightweight and optimized

Low memory use and smooth playback are goals of this project, and changes are measured against them.

- **A native app, not a web page** — the interface is not drawn by a built-in browser  
- **Little memory** — about 320 MB on Home with one plugin running, its Java included\*  
- **Only what is needed runs** — plugins start when you use them, and the video player loads when you first play something  
- **Easy on the processor** — the graphics card decodes and draws the video where it can. Drawing a 4K video there took 79 % less of the app's processor time\*  
- **Fits your PC** — the app sets its limits by how much memory the PC has; you can change them in **Settings → Performance**  

<sub>\* Measured on a fast Linux PC with version 0.5.2, the memory with the low-end profile. Your numbers depend on your PC, plugins and settings. Details: [docs/MEMORY.md](docs/MEMORY.md)</sub>

---

## Download

Get the latest build from the [Releases page](https://github.com/CeeSmag/cloudstream-desktop-unofficial/releases) (all builds are pre-releases):

| File | For |
|---|---|
| `CloudStream_<version>_x64-setup.exe` | Windows (x64) — installer |
| `CloudStream_<version>_x64_portable.exe` | Windows (x64) — one file, nothing to install |
| `CloudStream-<version>-x86_64.AppImage` / `-aarch64.AppImage` | Linux (Intel/AMD or ARM) |

Everything the app needs (video player, plugin runtime, and Java) is included. After install, the app can check for updates itself under **Settings → Updates & logs**.

---

## Getting started

CloudStream comes with **no shows or movies of its own**. Plugins bring them in, and your Home page is built from them.

<p align="center">
  <img src="docs/images/home-first-start.jpg" alt="Home on the first start: add a repository and install a plugin from it" width="800">
</p>

### 1. Open Repositories

On first launch Home is empty and tells you where to start: **Settings → Repositories**.

### 2. Add a repository

Press **Add repository**, paste its link (a `repo.json` address) or short code, and press **Add**.

<p align="center">
  <img src="docs/images/settings-add-repository.jpg" alt="Settings → Repositories: add a repository by its address" width="800">
</p>

### 3. Install plugins

Open the repository (or **Settings → Plugins** for all of them at once), install one or more plugins, then pick a provider from the dropdown in the top right. Home fills with rows and a featured title.

<p align="center">
  <img src="docs/images/settings-install-plugins.jpg" alt="An opened repository with its plugins and their Install buttons" width="800">
</p>

---

## What you can do

- **Home** — featured titles and rows from the provider you selected  
- **Browse** — filter and explore the catalog  
- **Search** — look up shows and movies across providers  
- **Library** — bookmarks and continue watching  
- **Player** — hardware-accelerated playback, source switching, and skip intro when available  
- **Subtitles** — from your plugins or found online, and you can move them earlier or later while you watch  
- **Site checks** — when a site asks for a Cloudflare check, it appears on a small card inside the app, and only if it needs you  
- **Settings** — preferences, storage, updates, and extension management  

---

## Tips

- Switch providers with the dropdown in the top-right of the window.  
- If a stream fails, the app tries other working sources automatically.  
- Prefer trusted repositories only; you can remove a repository or uninstall a plugin anytime under **Settings → Plugins** and **Repositories**.  
- **Delete all saved data** (Settings → Storage) closes the app and runs a background wipe helper to remove all local settings, plugins, history, and caches.

---

## For developers

Build instructions, architecture, and contribution rules live in:

- [AGENTS.md](AGENTS.md) — codebase map and how-to recipes  
- [RULES.md](RULES.md) — coding invariants and quality gates  
- [docs/QA.md](docs/QA.md) — QA verification matrix and release sign-off  
- [docs/RELEASING.md](docs/RELEASING.md) — how releases are built and signed  

Quality gates (same checks as CI):

```bash
just gates
```

Run the product UI (`cloudstream` from `app_shell` + Slint):

```powershell
# Windows: build the JVM sidecar once, then run
just sidecar
just run
# equivalent: cargo run -p app_shell
```

```bash
# Linux: build an AppImage once (caches sidecar + JRE under target/bundle-cache), then run
bash scripts/build_release.sh --install-deps   # Debian/Ubuntu; once
bash scripts/build_release.sh                  # AppImage → dist/
just run
# or: cargo run -p app_shell
# (just run reuses CS_SIDECAR_HOME / CS_SIDECAR_JAVA_HOME from target/bundle-cache when set)
```

Release artifacts (also built by `.github/workflows/release.yml` on a `v*` tag):

| OS | Command | Output in `dist/` |
|---|---|---|
| Windows | `powershell -File scripts/build_release.ps1` | installer + portable (`-Kind` for one) |
| Linux | `bash scripts/build_release.sh` | `CloudStream-<ver>-<arch>.AppImage` for this CPU |

`ui_app` (egui) is reference-only; it is not the product shell.

---

## License

GNU General Public License v3.0 or later (GPL-3.0-or-later). See [LICENSE](LICENSE).
