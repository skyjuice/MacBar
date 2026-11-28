# MacBar

A lightweight, native macOS floating developer system monitor written in **Rust**, inspired by Apple's **Liquid Glass** and **Frosted Glass** design languages.

MacBar sits cleanly in the **center of your macOS top menu bar** (automatically notch-aware on MacBooks) — or **drag it anywhere** across single or multi-monitor setups. With a single hover or click, it smoothly cascades open like a waterfall to show real-time CPU, Memory, Storage, Network, Listening Dev Ports, and Top Processes that macOS does not ship in the bar by default.

> **Part of the Mac Utility Suite by [`skyjuice`](https://github.com/skyjuice)** — engineered to run seamlessly alongside **[MacMouse](https://github.com/skyjuice/MacMouse)** (native mouse, 3D button tester & MacBook Trackpad utility) and upcoming **MacKeys** (native macOS keyboard utility).

---

## Screenshots

<p align="center">
  <strong>Compact Menu-Bar Pill (24px, sits dead-center in the top bar or drags anywhere)</strong><br/><br/>
  <img src="docs/screenshots/pill.png" alt="MacBar compact floating top-bar pill" width="352" />
</p>

| Liquid Glass (System HUD) | Frosted Glass (72% Opacity) | Developer Ports & Processes |
| :---: | :---: | :---: |
| <img src="docs/screenshots/liquid-glass.png" alt="MacBar Liquid Glass HUD" width="290" /> | <img src="docs/screenshots/frosted-glass.png" alt="MacBar Frosted Glass HUD" width="290" /> | <img src="docs/screenshots/dev-ports.png" alt="MacBar Dev Ports and Processes" width="290" /> |

---

## What It Is

MacBar is a standalone ~2 MB native Rust macOS utility designed for developers who want instant, glanceable system and dev-server visibility without opening Activity Monitor or Terminal:

- **Native macOS Glass Themes**: Uses macOS 26/27's native `NSGlassEffectView` (with automatic `NSVisualEffectView` vibrancy fallback on macOS 13–15), supporting both **Liquid Glass** and **Frosted Glass**, **Dark / Light** tones, and a live **Glass Opacity** slider (`0%–100%`).
- **Top-Center Dock & 120Hz Drag Anywhere**: Centers inside the top menu bar (or neatly below a MacBook camera notch), drags smoothly anywhere across monitors at 120Hz, magnetically snaps back when dragged near top-center, and remembers its position across restarts.
- **Smooth Waterfall Morph (+ Pin)**: Hover or click to smoothly expand (`290ms` quartic ease-out window morph + staggered top-to-bottom waterfall card cascade), or **Pin (`📌`)** open while watching builds.
- **Menu Bar Background Mode & Native Login Items**: Hide the floating pill anytime (`—` or `⌘W`) while MacBar stays running in the macOS Menu Bar with a crisp Retina status icon + live `CPU%` badge; register **Launch at Login** via Apple’s native macOS 13+ `SMAppService.mainApp` (displaying MacBar’s real Liquid Glass app icon in System Settings → Login Items) with single-instance lock protection.
- **Developer Telemetry (100% Local)**:
  - **CPU**: Global `%`, live SVG sparkline, per-core live bar equalizer, `1m / 5m / 15m` load averages, chip model.
  - **Memory**: Activity Monitor–aligned Used / Total GB (`Active + Wired + Compressed` via `vm_stat`), Swap usage, and Memory Pressure badge (`Nominal` / `Elevated` / `Critical`).
  - **Storage & Drives**: Mounted internal & external drives (filtering out read-only `.dmg` installer mounts), Finder-aligned Free / Total GB, `%` used, and live Disk Read / Write MB/s.
  - **Network**: Live Download `↓` & Upload `↑` throughput with dual sparkline, active interface (`en0`, etc.), local IP, VPN/tunnel indicator, and session totals.
  - **Dev & Ports Tab**: Active listening local TCP ports (`:3000`, `:5173`, `:5432`, `:6379`, etc.) with stack badges and 1-click **Open in Browser** or **Kill PID (`SIGTERM`)**, Docker / OrbStack / Colima container count, Top CPU & RAM processes, Thermal state, Battery / Uptime, and 1-click **Copy Report**.

---

## Requirements

- **macOS 13.0+** (Apple Silicon or Intel; uses native `NSGlassEffectView` on macOS 26/27 and `NSVisualEffectView` on macOS 13–15)
- **Rust toolchain** (`cargo` / `rustc`) and Xcode Command Line Tools (to build from source)

---

## Installation

### Option 1: Download & Double-Click Install from GitHub Releases (Easiest)

Download the latest release from **[GitHub Releases](https://github.com/skyjuice/MacBar/releases/latest)**:

- **Double-Click Installer (`.pkg`)** — Download `MacBar-v*.pkg`, double-click to install directly into `/Applications/MacBar.app` (launches automatically when finished).
- **Drag-to-Applications (`.dmg`)** — Download `MacBar-v*.dmg`, double-click to open, and drag **MacBar** into **Applications**.
- Once open, click **`At Login: On`** inside the HUD (or **Launch at Login** in the menu bar tray icon) so MacBar starts automatically after every Mac restart.

> **First-Launch macOS Gatekeeper Note**: Because open-source builds are ad-hoc signed rather than notarized with a paid Apple Developer ID:
> - **For `.pkg`**: Right-click (Control-click) the `.pkg` → **Open** → **Open**.
> - **For `.dmg` / `.app`**: If macOS blocks the first launch, open **System Settings → Privacy & Security → Open Anyway**, or run once in Terminal:
>   ```bash
>   xattr -cr /Applications/MacBar.app
>   ```

### Option 2: Build & Install from Source (with Launch at Login)

```bash
git clone https://github.com/skyjuice/MacBar.git
cd MacBar
./scripts/install.sh
```

This builds the optimized release binary, bundles `MacBar.app` with its app icon, installs it to `/Applications/MacBar.app`, enables **Launch at Login**, and starts MacBar right away.

### Option 3: Build Local `.dmg` / `.pkg` Installers

```bash
./scripts/build_dmg.sh   # Creates MacBar.dmg
./scripts/build_pkg.sh   # Creates MacBar-v0.2.1-<arch>.pkg
```

### Option 4: Run Directly from Source

```bash
cargo run --release
```

### Uninstall

```bash
./scripts/uninstall.sh
```

Stops MacBar, disables and removes the LaunchAgent, and deletes `/Applications/MacBar.app`. User settings remain in `~/Library/Application Support/macbar/config.json` unless you delete that directory manually.

---

## How to Use It

| Action | Behavior |
| --- | --- |
| **Hover** or **Click** the pill | Smoothly waterfalls open into the full developer HUD |
| **Drag** the pill or HUD header | Move anywhere on any display (position auto-saves) |
| **Double-click** pill/header or click `⌖` | Snap back to Top Center |
| **`Liquid` / `Frosted`** button | Switch between Liquid Glass and Frosted Glass themes |
| **`☾` / `☀`** button | Toggle Dark and Light glass tones |
| **`Hover` / `Click`** button | Switch between Hover-to-expand and Click-only mode |
| **`📌`** button | Pin the HUD open while monitoring builds |
| **Opacity slider** (`0%–100%`) | Dial glass translucency live (also in Tray Menu presets) |
| **`—` / `⌘W`** | Hide floating pill to Menu Bar (live `CPU%` appears beside tray icon when `Menu Bar: On`) |
| **`⌘Q` / `Alt+Q`** | Quit MacBar cleanly |
| **`Menu Bar: On / Off`** | Choose whether closing/hiding keeps MacBar running in the Menu Bar |
| **`At Login: On / Off`** | Toggle native `SMAppService` Launch at Login after macOS reboot/login |
| **`Dev & Ports`** tab | Inspect local listening TCP ports, **Open ↗** in browser, or **Kill** stuck dev processes |
| **`Copy Report`** | Copy a clean Markdown system snapshot to your clipboard |
| **Menu bar tray icon** | Toggle HUD, Show/Hide Floating Pill, Snap Center, Glass/Opacity presets, Menu Bar mode, Launch at Login, or Quit |

Settings are persisted automatically to `~/Library/Application Support/macbar/config.json`.

---

## Architecture & Privacy

```text
MacBar/
├── assets/index.html        # Embedded Liquid Glass & Frosted Glass HUD UI
├── src/
│   ├── main.rs              # 120Hz morph animation, drag handler, tray icon, IPC, single-instance lock
│   ├── macos.rs             # Native AppKit / CoreGraphics / NSGlassEffectView / NSVisualEffectView bridge
│   ├── config.rs            # Persistent JSON settings (theme, tone, opacity, position, trigger)
│   ├── autostart.rs         # macOS LaunchAgent manager (~/Library/LaunchAgents/dev.macbar.app.plist)
│   └── telemetry/
│       ├── mod.rs           # Background telemetry collector & rolling history buffers
│       ├── system.rs        # CPU, vm_stat Memory, Disks, Network, Top Processes
│       ├── dev.rs           # Listening TCP dev ports (lsof), container runtime check, SIGTERM helper
│       └── power.rs         # Battery & macOS Thermal State
└── scripts/
    ├── bundle_app.sh        # Builds signed MacBar.app with generated AppIcon.icns
    ├── install.sh           # Installs to /Applications and enables Launch at Login
    ├── uninstall.sh         # Cleanly removes app and LaunchAgent
    ├── build_dmg.sh         # Packages MacBar.dmg drag-to-Applications image
    └── build_pkg.sh         # Packages MacBar.pkg double-click macOS installer
```

- **100% Local & Private**: MacBar makes **zero** outbound network requests, collects zero analytics, and never transmits system data anywhere.

---

## Compatible Companion Apps (Mac Utility Suite)

MacBar is built by the same developer ([`skyjuice`](https://github.com/skyjuice)) as part of a cohesive suite of lightweight, native **Rust** macOS utilities sharing the same **Liquid Glass & Frosted Glass** aesthetic, zero-Electron footprint, Menu Bar background mode, and native `SMAppService` Launch at Login:

| App | Purpose | Status |
| --- | --- | --- |
| **[MacBar](https://github.com/skyjuice/MacBar)** | Native floating Liquid Glass developer system monitor & dev-ports HUD for the macOS top bar | Available (`v0.2.1`) |
| **[MacMouse](https://github.com/skyjuice/MacMouse)** | Native mouse configuration, 360° 3D button tester, custom shortcuts, DPI/polling control & MacBook Trackpad isolation | Available (`v0.1.0`) |
| **MacKeys** | Native macOS keyboard remapping, layers, and shortcut productivity companion | Coming soon |

All apps in the suite run completely independently with isolated config files, separate bundle identifiers, and compatible Menu Bar icons so you can run them together with zero conflicts.

---

## Open Source License & Disclaimer

MacBar is free, open-source software released under the **MIT License** — see [LICENSE](LICENSE) for full terms.

### Disclaimer

- **Provided "AS IS"**: This software is provided *"as is"*, without warranty of any kind, express or implied, including but not limited to merchantability, fitness for a particular purpose, or non-infringement. Use it at your own risk.
- **No Affiliation with Apple**: *Apple*, *macOS*, *Mac*, *Activity Monitor*, and *Liquid Glass* are trademarks of Apple Inc. MacBar is an independent, community-built open-source project and is not affiliated with, endorsed by, or sponsored by Apple Inc.
- **System & Process Actions**: MacBar reads local system metrics (`sysinfo`, `vm_stat`, `lsof`, `pmset`, `sysctl`), creates a user-level LaunchAgent (`~/Library/LaunchAgents/dev.macbar.app.plist`) only when **Launch at Login** is enabled, and provides a one-click **Kill (`SIGTERM`)** action for local processes and dev ports. Make sure you only terminate processes you intend to stop.
- **Contributions**: Issues, bug reports, and pull requests are welcome!
