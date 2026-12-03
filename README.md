<div align="center">

<img src="res/icon-128.png" width="104" alt="Wallpapo">

# Wallpapo

A free adaptive live wallpaper for Windows, macOS and Linux that makes your desktop icons part of the scenery.

[![License](https://img.shields.io/github/license/khasky/wallpapo)](LICENSE) [![Version](https://img.shields.io/github/v/release/khasky/wallpapo?color=blue)](https://github.com/khasky/wallpapo/releases/latest) [![GitHub issues](https://img.shields.io/github/issues/khasky/wallpapo)](https://github.com/khasky/wallpapo/issues) [![Downloads](https://img.shields.io/github/downloads/khasky/wallpapo/total)](https://github.com/khasky/wallpapo/releases) [![Build](https://github.com/khasky/wallpapo/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/khasky/wallpapo/actions/workflows/build.yml) ![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-blue.svg) [![Sponsor](https://img.shields.io/badge/sponsor-%E2%9D%A4-ea4aaa.svg?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/khasky) [![Emojery](https://api.emojery.app/badge/github/khasky/wallpapo.svg)](https://emojery.app/react?t=github/khasky/wallpapo)

[Features](#features) · [Why Wallpapo?](#why-wallpapo) · [Themes](#themes) · [Install](#installation) · [Privacy Notes](#privacy-notes) · [Development](#development) · [Troubleshooting](#troubleshooting) · [Contributing](#contributing) · [Reporting a vulnerability](#reporting-a-vulnerability) · [Support](#support) · [License](#license)

<img src="docs/screenshots/beach.webp" width="760" alt="Beach theme: the shoreline curves around desktop icons">

<sub>Built with <b>Rust</b> · <b>Win32</b> · <b>WebView2</b> · <b>WebGL</b></sub>

</div>

## Features

- **Adaptive scenery** — The scene reads the real positions of your desktop icons: shorelines, clearings and clouds form around them, and the landscape reshapes smoothly when you move, add or remove an icon. No AI, account or API key.
- **35 themes** — From beaches, auroras and coral reefs to neon cities, blueprints and a room that is fine, actually, each with its own settings saved between sessions. See [Themes](#themes).
- **Multiple monitors** — Every monitor gets its own layout of the shared theme. **Cross-screen sync** joins them into one continuous scene; **Primary monitor only** leaves the others alone.
- **Your own themes** — Import an HTML page, a ZIP or a folder. Imported themes run in a sandbox with a strict content policy and no network access.
- **Sharing** — Export an image or a short animation of the current theme. Exports use sample icons, never a screenshot of your desktop or real file names.
- **Made for the desktop** — Tray icon, start at sign-in, an automatic pause (Windows) while a window is maximized or full-screen, and a lower frame rate in low power mode or on battery.
- **Portable and free** — One folder, no installer, no sign-in, no purchases, no telemetry.

## Why Wallpapo?

Animated wallpapers usually play a picture behind your icons. Wallpapo builds the picture **around** them.

|                                 | **Wallpapo** | [Deskland](https://deskland.app/) | [Wallpaper Engine](https://www.wallpaperengine.io/) | [Lively Wallpaper](https://github.com/rocksdanister/lively) | Windows Spotlight |
| ------------------------------- | :----------: | :-------------------------------: | :-------------------------------------------------: | :---------------------------------------------------------: | :---------------: |
| Windows / macOS / Linux         |    ✅ ✅ ✅    |       ✅ ✅ ❌       |                       ✅ ❌ ❌                       |                           ✅ ❌ ❌                            |      ✅ ❌ ❌       |
| Scene adapts to desktop icons   |      ✅      |        ✅         |                         ❌                          |                             ❌                              |        ❌         |
| Animated wallpaper              |      ✅      |        ✅         |                         ✅                          |                             ✅                              |        ❌         |
| Multiple monitors               |      ✅      |        ✅         |                         ✅                          |                             ✅                              |        ✅         |
| Import your own HTML themes     |      ✅      |        ✅         |                         ✅                          |                             ✅                              |        ❌         |
| All themes free                 |   ✅ (35)    | ⚠️ 2 free, rest paid |                      ❌ _paid_                      |                             ✅                              |        ✅         |
| Open source                     |   ✅ GPL-3   | ⚠️ Preview only |                         ❌                          |                          ✅ GPL-3                           |        ❌         |

<details>
<summary><b>More screenshots</b></summary>

<br>

<img src="docs/screenshots/meadow.webp" width="760" alt="Meadow theme: icons hide in clouds that cast shadows on the grass">

<sub><b>Meadow</b> — icons hide in white clouds that cast dark green shadows.</sub>

<br><br>

<img src="docs/screenshots/maldives.webp" width="760" alt="Maldives theme: turquoise water and sand between coral reefs">

<sub><b>Maldives</b> — turquoise water and pale sand, with little fish between the reefs.</sub>

</details>

## Themes

| Theme | What you see |
| ----- | ------------ |
| **Beach** | The shoreline curves around your files as waves roll up the sand. |
| **Meadow** | A pen-and-wash meadow where icons hide in clouds that cast shadows on the grass. |
| **Maldives** | Turquoise water and pale sand, with schools of fish between coral reefs. |
| **Lake** | Watercolor grass around a clear lake with crisp cloud reflections. |
| **Sky** | A cartoon sky where icons sit on puffy clouds — day, dusk or night. |
| **Ocean** | A blue ocean seen from above; icons hide in clouds whose shadows fall on the sea. |
| **Forest**, **Pink Forest** | A clearing ringed by swaying trees, or translucent pink watercolor treetops. |
| **Hand-drawn City**, **Colorful City** | Bird's-eye town maps; icons sit in the squares. |
| **Old Map**, **Nautical Chart** | Parchment maps with roads and wagons, or sea routes, ships and sea monsters. |
| **Lotus Pond** | Lotus leaves and koi that leave ripples around the icons. |
| **Cosmos** | Screen-printed deep space; planets and rings stay clear of the icons. |
| **Liquid Glass** | A twilight mirror horizon with icons inside clear glass cards. |
| **Northern Lights** | Icons rest on ice floes while aurora curtains ripple across a polar night. |
| **Desert Dunes** | Wind ripples bend around calm hollows while a caravan crosses the sand. |
| **Autumn Park** | Gravel paths open around icons under maple canopies and falling leaves. |
| **Winter Village** | Trodden snow paths, cottages with smoking chimneys, snowfall — day or night. |
| **Coral Reef** | Sandy clearings in a shallow reef with fish swimming around them. |
| **Rice Terraces** | Flooded terraces leveled into a paddy under each icon, clouds reflected in the water. |
| **Volcanic Island** | Lava rivers cool to stone before they reach your icons. |
| **Neon City** | Icons are glowing tower roofs above neon streets and light trails. |
| **Japanese Garden** | Icons are the stones in a zen garden of raked rings and cherry petals. |
| **Savanna** | Acacia shade around icons while elephants and giraffes cross the plain. |
| **Rainy Window** | Rain-streaked glass wiped clear around icons, city lights blurred behind. |
| **Candy Land** | Marshmallow islands, gumdrops, lollipops and cotton-candy clouds. |
| **Pixel World** | A retro tile map: stone plazas, dirt roads and a tiny wandering hero. |
| **Underwater Abyss** | Icons glow like anemones in the deep while jellyfish drift by. |
| **Blueprint** | Dashed frames and dimension lines around every icon, turning gears. |
| **Touch Grass** | Concrete everywhere except around your icons, where grass breaks through. |
| **Doomscroll** | An endless feed scrolls behind your icons, which are pinned posts collecting hearts. |
| **Vaporwave Mall** | Striped sunset, neon grid and marble plinths. A E S T H E T I C. |
| **Brainrot Aquarium** | Goofy meme fish crowd around your icons and blurt internet slang. |
| **This Is Fine** | The room is on fire, but every icon has a calm rug and a warm mug. |

## Installation

Download the file for your system from the [Releases](https://github.com/khasky/wallpapo/releases/) page:

| System | File |
| ------ | ---- |
| Windows 10 / 11 | `Wallpapo-<version>-windows-x64-setup.exe` (installer), `.msi`, or `-portable.zip` |
| macOS 11+ (Apple silicon / Intel) | `Wallpapo-<version>-macos-arm64.dmg` / `-macos-x64.dmg` |
| Linux (x64) | `Wallpapo-<version>-linux-x64.AppImage` or `.deb` |

### Quick Start Guide

| Step | What to do |
| ---- | ---------- |
| 1 | Install it (or extract the portable ZIP to a folder you keep). |
| 2 | Run Wallpapo. Settings open on the first launch; afterwards the app lives in the tray / menu bar. |
| 3 | Pick a theme. Turn on **Start with Windows** (**Start at login** on macOS and Linux) to have it after every sign-in. |

> **Windows** needs the Microsoft Edge **WebView2 Runtime**, which ships with Windows 11 and current Windows 10. The builds are not code-signed yet, so the first launch may show a SmartScreen warning — see [Troubleshooting](#troubleshooting).
>
> **macOS**: the app is not notarized yet — right-click it and choose **Open** the first time. Allow Wallpapo to control **Finder** when asked: that is how it learns where your desktop icons are.
>
> **Linux** needs WebKitGTK 4.1 and GTK 3 (`libwebkit2gtk-4.1-0`, pulled in by the `.deb`). The wallpaper sits on the desktop in X11 sessions; Wayland compositors do not let apps place a window there yet. Icon adaptation is Windows and macOS only for now: on Linux the themes run without it.

### Platform support

| | Windows | macOS | Linux |
| --- | :---: | :---: | :---: |
| Live themes, settings, sharing | ✅ | ✅ | ✅ |
| Scenery flows around desktop icons | ✅ | ✅ (via Finder) | ❌ not yet |
| Wallpaper below the desktop icons | ✅ | ✅ | ✅ X11, ❌ Wayland |
| Pause while a window is maximized | ✅ | ❌ | ❌ |
| Global hotkey `Ctrl+Alt+H` | ✅ | ❌ | ❌ |

### Command line

| Command | What it does |
| ------- | ------------ |
| `Wallpapo.exe` (`Wallpapo` on macOS / Linux) | Starts the wallpaper, or opens the settings of the instance that is already running. |
| `Wallpapo.exe --settings` | Opens the settings window of the running instance. |
| `Wallpapo.exe --menu` | Opens the tray menu of the running instance (settings on macOS / Linux). |
| `Wallpapo.exe --exit` | Stops the running instance and restores the normal wallpaper. |

## Privacy Notes

- Wallpapo makes no network requests of its own: no account, analytics, update check or store.
- Icon positions are read locally to shape the scene.
- Settings, the log and imported themes are kept in `%LOCALAPPDATA%\Wallpapo`.
- Imported themes are served from a private virtual host with a content security policy; every other request is refused.

## Development

You need Rust stable and Node.js 22+ (for the scene test and the release scripts), plus:

- **Windows**: the x64 **MSVC** toolchain with the C++ Build Tools and the **Windows SDK** (its `rc.exe` embeds the icon and version), and Windows PowerShell 5.1 or PowerShell 7;
- **macOS**: the Xcode command line tools;
- **Linux**: `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev libxdo-dev`.

Most of the host is shared: [`src/core.rs`](src/core.rs) holds the settings protocol, persistence and sharing; settings, local theme import and the helpers in `util.rs` are platform-neutral, and every page in [`web`](web) runs unchanged on all three systems. Only the window layer differs:

- **Windows** ([`src/app.rs`](src/app.rs) and the other Win32 modules): windows attached below the desktop icons through the `windows` crate, WebView2 through `webview2-com`;
- **macOS and Linux** ([`src/unix`](src/unix)): one host on `tao` windows at desktop level, `wry` webviews (WKWebView / WebKitGTK) and `tray-icon`; pages keep using the same `chrome.webview` API through a small shim.

A build run from `target/release` uses the [`web`](web) folder directly.

### Build & Test

```powershell
cargo fmt --check
cargo test --locked
node --test tests/scene-clock.test.mjs
.\build.ps1                      # Windows: target/Wallpapo-Windows-x64.zip
.\tests\local-theme-smoke.ps1    # Windows: imports a ZIP theme and checks it in WebView2
```

Installers are made with [cargo-packager](https://github.com/crabnebula-dev/cargo-packager) from the `[package.metadata.packager]` section of `Cargo.toml`:

```bash
cargo install cargo-packager@0.11.8 --locked
cargo build --release --locked
node scripts/packager-windows.mjs   # Windows only: bundles WebView2Loader.dll (edits Cargo.toml in place)
cargo packager --release            # nsis/wix, app/dmg or appimage/deb for the current system
```

### GitHub releases (CI)

Every push and pull request runs the [Build](.github/workflows/build.yml) workflow: formatting, `clippy -D warnings` and the tests on Windows, macOS and Linux, plus the WebView2 smoke test on Windows. Pushing a `v*` tag also checks that the tag matches `Cargo.toml`, creates a draft release, builds the installers on four runners (Windows x64, Linux x64, macOS arm64 and x64), renames them to `Wallpapo-<version>-<os>-<arch>…`, adds `SHA256SUMS.txt` and publishes the release with notes from [CHANGELOG.md](CHANGELOG.md). A manual `workflow_dispatch` run builds every installer and keeps them as CI artifacts without publishing.

Cutting a release is one command followed by a push:

```powershell
node scripts/release.mjs          # or: major | minor | patch | 1.2.3
git push --follow-tags
```

The script picks the next version from the commits since the last tag (`feat` → minor, `!` or `BREAKING CHANGE` → major, anything else → patch), updates `Cargo.toml` and `Cargo.lock`, writes the changelog section, commits `chore(release): X.Y.Z` and tags `vX.Y.Z`.

## Troubleshooting

<details>
<summary><b>Windows protected your PC (SmartScreen)</b></summary>

The archive is not code-signed yet. Click **More info → Run anyway**, or right-click the ZIP before extracting, open **Properties** and tick **Unblock**.

</details>

<details>
<summary><b>The wallpaper does not appear</b></summary>

Install the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) and start Wallpapo again. If it stays blank, run `Wallpapo.exe --exit`, start it again and check `%LOCALAPPDATA%\Wallpapo\host.log`.

</details>

<details>
<summary><b>The animation stops</b></summary>

Wallpapo pauses while a window is maximized or full-screen, or when you pause it from the tray. It resumes on its own once the desktop is visible again.

</details>

<details>
<summary><b>Start with Windows cannot be turned on</b></summary>

Windows may have disabled the startup entry in **Task Manager → Startup apps**. Enable **Wallpapo** there, then toggle the setting again.

</details>

## Contributing

Contributions are welcome! Fork the repo, create a branch, and open a pull request.

Commits follow [Conventional Commits](https://www.conventionalcommits.org/) (e.g. `feat(themes): …`, `fix(host): …`). Run `git config core.hooksPath .githooks` after cloning to enable the `commit-msg` check; CI applies the same check to pull request titles.

## Reporting a vulnerability

**Please do not open a public issue for security problems.**

Report privately through GitHub's [Security Advisories](https://github.com/khasky/wallpapo/security/advisories/new) ("Report a vulnerability"). Include:

- what the issue is and where,
- steps to reproduce,
- the impact you expect.

You'll get an acknowledgement, and we'll coordinate a fix and disclosure timeline with you.

## Support

If **Wallpapo** is useful to you, you can support development:

- [GitHub Sponsors](https://github.com/sponsors/khasky)
- [Patreon](https://www.patreon.com/khasky)
- [Buy Me a Coffee](https://www.buymeacoffee.com/khasky)

## License

This project is licensed under GPL-3.0. See the [LICENSE](./LICENSE) file for details.
