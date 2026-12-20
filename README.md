<div align="center">

<img src="docs/images/hero-banner.png" alt="Vellum v0.1.0 — Lightweight GPU Wallpaper Engine" width="100%" />

<br />

[![Latest Release](https://img.shields.io/github/v/release/SusantiYanto/Vellum?style=for-the-badge&logo=github&label=Release&color=F4F4F6&labelColor=18181C)](https://github.com/SusantiYanto/Vellum/releases/latest)
[![Platforms](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux%20%7C%20macOS-34D399?style=for-the-badge&labelColor=18181C)](https://susantiyanto.github.io/Vellum/)
[![Built With](https://img.shields.io/badge/Engine-Rust%20%2B%20wgpu-E4E4EA?style=for-the-badge&logo=rust&labelColor=18181C)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-9C9CA8?style=for-the-badge&labelColor=18181C)](#license)

<p>
  <strong>A lightweight, GPU-accelerated desktop wallpaper engine written in Rust.</strong><br />
  Engineered for <strong>~25 MB idle RAM</strong>, <strong>0% idle CPU/GPU</strong>, <strong>30 real-time 60 FPS GPU transitions</strong>, native hardware video decoding, and <strong>100% offline privacy</strong>.
</p>

<p>
  <a href="https://susantiyanto.github.io/Vellum/"><strong>⬇ Download Vellum v0.1.0</strong></a> ·
  <a href="#-whats-new-in-v010"><strong>✨ What's New in v0.1.0</strong></a> ·
  <a href="#-key-features"><strong>✦ Key Features</strong></a> ·
  <a href="#-downloads-v010"><strong>📦 All Installers</strong></a> ·
  <a href="#-keyboard-shortcuts--cli"><strong>⌨️ Hotkeys &amp; CLI</strong></a> ·
  <a href="#-building-from-source"><strong>🛠️ Build from Source</strong></a>
</p>

</div>

---

## ✨ What's New in v0.1.0

- **⚡ Ultra-Light Two-Process Architecture:** Background GPU wallpaper daemon (`~25 MB` working set with idle OS memory trimming and zero render loop on static images) paired with an isolated on-demand Settings UI (`0 MB` UI RAM once closed).
- **🎬 Native In-Process Hardware Video Decoding:** Decodes `.mp4` / `.mov` / `.m4v` / `.wmv` natively on Windows via **Windows Media Foundation + D3D11VA** (zero `ffmpeg.exe` child process, zero-allocation NV12 frame recycling), with automatic seamless **FFmpeg** fallback for `.webm`, `.mkv`, `.avi`, Linux (`VA-API`), and macOS (`VideoToolbox`).
- **🌊 30 Real-Time 60 FPS GPU Transitions:** Lazy-compiled WGSL shaders with LRU pipeline caching across 5 categories (*Classic*, *Geometric*, *Fluid & Optical*, *3D & Physical*, *Stylized & Retro*), plus `Random (All 30)` and live desktop preview.
- **🖤 Monochrome Swiss UI & Custom Dark System Tray:** 1-click wallpaper switching with smooth non-blocking loading animations, playlists rail, multi-select batch actions, auto-copy into Vellum's managed folder, and a custom per-pixel-alpha dark System Tray popup with floating Active Playlist flyout.
- **🌐 Cross-Platform & Bilingual:** Full support for **Windows 10/11 (including 24H2/25H2)**, **Linux**, and **macOS**, shipping in **English** (default) with instant **Bahasa Indonesia** toggle.

---

## 🖼️ Interface & Custom Dark Tray

<p align="center">
  <img src="docs/images/screenshot-settings.png" alt="Vellum Settings Interface" width="100%" />
</p>

<p align="center">
  <img src="docs/images/screenshot-tray.png" alt="Vellum Custom Dark System Tray Menu & Active Playlist Flyout" width="88%" />
</p>

---

## ✦ Key Features

| Category | Highlights |
| :--- | :--- |
| **⚡ Ultra-Lightweight (Rust + `wgpu`)** | Single ~10.7 MB native binary, `DX12` (Windows) / `Vulkan` (Linux) / `Metal` (macOS), ~25 MB idle working set, **0% CPU/GPU** on static wallpapers. |
| **🎬 All Media Formats** | Static images (`JPG`, `JPEG`, `PNG`, `BMP`, `WebP`, `TIFF`), streaming animated images (`GIF`, animated `WebP`), and hardware-accelerated videos (`MP4`, `MKV`, `WebM`, `MOV`, `AVI`). |
| **🌊 30 GPU Transitions (60 FPS)** | Fade, Slide, Zoom, Wipe, Diagonal Wipe, Circle Grow, Iris Shrink, Clock Sweep, Diamond, Split Curtain, Venetian Blinds, Grid Flip, Hexagon, Wave Sweep, Water Ripple, Vortex Swirl, Fluid Morph, Ember Burn, Ink Bleed, Optical Blur, Whip Zoom, 3D Cube, Page Curl, 3D Doorway, Pinwheel, Dissolve, RGB Glitch, Pixelate, Liquid Melt, Kaleidoscope. |
| **📂 Playlists, Auto-Copy & Multi-Select** | Imported or drag-and-dropped media is automatically copied into Vellum's managed `wallpapers/` folder with deduplication. Multi-select cards to batch-create playlists, add to playlists, or delete. |
| **🎮 Smart Auto-Pause** | Automatically pauses playback when a fullscreen game/app is active, the screen is locked, or on battery power — tearing down decoders after 12s for **0% gaming overhead**. |
| **🖥️ Multi-Monitor Native** | `Same`, `Per-Monitor` (independent wallpaper per display), and `Span` across monitors with `Fill`, `Fit`, `Stretch`, and `Center` scaling. |
| **⌨️ Global & Per-Wallpaper Hotkeys** | Customizable global shortcuts for playback & navigation plus custom per-wallpaper instant-switch hotkeys with conflict detection. |
| **🔇 Zero-Overhead Audio & Privacy** | Muted by default (zero audio devices opened); 100% local & offline with no telemetry, accounts, or cloud dependencies. |

---

## 📊 Performance Comparison

| Metric | **Vellum (Rust)** | **Wallpaper Engine (C++)** | **Lively Wallpaper (.NET)** |
| :--- | :--- | :--- | :--- |
| **Binary / Install Size** | **~10.7 MB** (single binary) | ~200–400 MB | ~350–600 MB |
| **RAM — Static Image** | **~20–30 MB** *(measured 25.3 MB)* | ~40–90 MB | ~130–250 MB |
| **RAM — 1080p MP4 Video** | **~45–90 MB** *(in-process HW decode)* | ~70–140 MB | ~200–400 MB |
| **CPU — Static / Idle** | **~0%** *(no render loop)* | **~0%** | ~0–1% |
| **CPU — 1080p 30 FPS Video** | **~1–3%** *(HW decode)* | **~1–3%** | ~2–7% |
| **Gaming / Auto-Pause** | **0% CPU/GPU** *(decoders unloaded)* | **0% CPU/GPU** | ~0–1% CPU/GPU |
| **OS Support** | **Windows · Linux · macOS** | Windows only | Windows only |
| **Privacy & Price** | **Free, 100% offline** | Paid (Steam) | Free, open-source |

---

## 📦 Downloads (v0.1.0)

Visit the [**Vellum Download Page**](https://susantiyanto.github.io/Vellum/) (auto-detects your OS) or grab packages directly from [**GitHub Releases (v0.1.0)**](https://github.com/SusantiYanto/Vellum/releases/latest):

### 🪟 Windows (Windows 10 &amp; Windows 11, including 24H2 / 25H2)
| Package | File | Description |
| :--- | :--- | :--- |
| **Windows 64-bit Installer (Recommended)** | `Vellum_0.1.0_windows_x64-setup.exe` | Inno Setup installer with Start Menu, Desktop shortcut, &amp; autostart option |
| **Windows 64-bit MSI** | `Vellum_0.1.0_windows_x64.msi` | Standard 64-bit Windows MSI installer package |
| **Windows 64-bit Portable** | `Vellum_0.1.0_windows_x64_portable.exe` / `.zip` | Runs anywhere with zero installation (`portable.flag` included in `.zip`) |
| **Windows 32-bit (`x86`)** | `Vellum_0.1.0_windows_x86-setup.exe` / `.msi` / `.zip` | Full support for 32-bit Windows systems |

### 🐧 Linux (`x86_64` / `amd64`)
| Distro / Format | File | Install / Run Command |
| :--- | :--- | :--- |
| **Universal Linux (AppImage)** | `Vellum_0.1.0_linux_amd64.AppImage` | `chmod +x Vellum_*.AppImage && ./Vellum_*.AppImage` |
| **Ubuntu / Debian / Mint / Pop!_OS** | `Vellum_0.1.0_linux_amd64.deb` | `sudo apt install ./Vellum_0.1.0_linux_amd64.deb` |
| **Fedora / RHEL / openSUSE** | `Vellum_0.1.0_linux_x86_64.rpm` | `sudo dnf install ./Vellum_0.1.0_linux_x86_64.rpm` |
| **Portable Tarball** | `Vellum_0.1.0_linux_x64_portable.tar.gz` | `tar -xzf Vellum_*_portable.tar.gz && ./Vellum_*/vellum` |

### 🍎 macOS (Apple Silicon M1–M4 &amp; Intel)
| Format | File | Description |
| :--- | :--- | :--- |
| **Universal Disk Image (Recommended)** | `Vellum_0.1.0_macos_universal.dmg` | Single universal `Vellum.app` for both Apple Silicon &amp; Intel Macs |
| **Universal Installer Package** | `Vellum_0.1.0_macos_universal.pkg` | Guided macOS installer placing `Vellum.app` in `/Applications` |
| **Apple Silicon (`arm64`)** | `Vellum_0.1.0_macos_arm64.dmg` / `_portable.zip` | Native Apple Silicon build (`Metal` + `VideoToolbox`) |
| **Intel (`x64`)** | `Vellum_0.1.0_macos_x64.dmg` / `_portable.zip` | Dedicated Intel x86_64 build |

> 🔐 **Integrity Verification:** SHA-256 checksums for every release binary are provided in `SHA256SUMS.txt` on the Releases page.
>
> 🍎 **macOS First Launch:** Because community builds are ad-hoc signed, on first open right-click `Vellum.app` → **Open**, or run `xattr -cr /Applications/Vellum.app`.
>
> 🎬 **FFmpeg Note:** Windows plays `.mp4`/`.mov`/`.m4v`/`.wmv` natively with zero dependencies. For `.webm`/`.mkv`/`.avi` (and video on Linux/macOS), install [FFmpeg](https://ffmpeg.org/) in your `PATH` or place it next to `vellum`.

---

## ⌨️ Keyboard Shortcuts &amp; CLI

### Default Global Hotkeys *(customizable in Settings → Shortcuts)*

| Shortcut | Action |
| :---: | :--- |
| `Ctrl + Alt + Right` | Next wallpaper |
| `Ctrl + Alt + Left` | Previous wallpaper |
| `Ctrl + Alt + R` | Random wallpaper |
| `Ctrl + Alt + Space` | Pause / Resume video |
| `Ctrl + Alt + M` | Mute / Unmute video audio |
| `Ctrl + Alt + W` | Open / Focus Vellum Settings |

### CLI Control Flags

```bash
vellum                     # Start background daemon (or focus Settings if already running)
vellum --settings          # Open the Settings UI window
vellum --set <path>        # Immediately apply an image or video wallpaper
vellum --next              # Switch to next wallpaper
vellum --prev              # Switch to previous wallpaper
vellum --random            # Switch to a random wallpaper
vellum --pause             # Toggle pause / resume
vellum --mute              # Toggle mute / unmute
vellum --status            # Print current daemon state as JSON
vellum --quit              # Gracefully stop the daemon
```

---

## 🛠️ Building from Source

### Project Structure
```text
Vellum/
├── src/
│   ├── main.rs            # Single-binary daemon / --settings UI / CLI entrypoint
│   ├── daemon/            # Event loop, global hotkeys, system tray & custom dark tray menu
│   ├── renderer/          # wgpu GPU renderer (DX12/Vulkan/Metal) & 30 WGSL transition shaders
│   ├── playback/          # Native Windows Media Foundation, FFmpeg NV12, animated GIF/WebP, audio
│   ├── platform/          # OS backends: windows.rs, linux.rs, macos.rs
│   └── ui/                # Monochrome Swiss egui Settings UI, icons, & async thumbnail cache
├── assets/                # Embedded fonts (Plus Jakarta Sans, DM Mono) & app icons (.png, .ico)
├── packaging/             # Windows Inno Setup / WiX, Linux .desktop, macOS Info.plist
├── docs/                  # GitHub Pages installer site & visual showcase assets
└── .github/workflows/     # Automated CI, GitHub Pages, and 18-package 3-OS Release pipeline
```

### Build Commands (Requires Rust 1.80+)
- **Windows:**
  ```powershell
  git clone https://github.com/SusantiYanto/Vellum.git
  cd Vellum
  cargo build --release
  .\target\release\vellum.exe
  ```
- **Linux (Ubuntu / Debian):**
  ```bash
  sudo apt update && sudo apt install -y \
    build-essential pkg-config libasound2-dev libgtk-3-dev \
    libayatana-appindicator3-dev libxdo-dev ffmpeg
  git clone https://github.com/SusantiYanto/Vellum.git
  cd Vellum
  cargo build --release
  ./target/release/vellum
  ```
- **macOS:**
  ```bash
  xcode-select --install && brew install ffmpeg
  git clone https://github.com/SusantiYanto/Vellum.git
  cd Vellum
  cargo build --release
  ./target/release/vellum
  ```

---

## License

<div align="center">
  <sub>Built with ✦ using <strong>Rust &amp; wgpu</strong> · Dual-licensed under <a href="LICENSE-MIT">MIT</a> or <a href="LICENSE-APACHE">Apache-2.0</a></sub>
</div>
