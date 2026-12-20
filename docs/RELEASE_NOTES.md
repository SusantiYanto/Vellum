## Vellum v0.1.0 — Initial Cross-Platform Release

**Vellum** is a lightweight, GPU-accelerated desktop wallpaper engine written in Rust — designed for **~25 MB idle RAM**, **0% idle CPU/GPU**, **30 real-time 60 FPS GPU transitions**, native hardware video decoding, and **100% offline privacy**.

### Highlights
- **Ultra-Light Two-Process Architecture:** Background GPU daemon (`DX12` on Windows, `Vulkan` on Linux, `Metal` on macOS) with zero render loop on static wallpapers and OS idle memory trimming, paired with an isolated on-demand Settings UI (`0 MB` UI RAM when closed).
- **Native Hardware Video Decoding:** In-process **Windows Media Foundation + D3D11VA** decoding for `.mp4` / `.mov` / `.m4v` / `.wmv` (zero `ffmpeg.exe` child process, zero-allocation NV12 frame recycling), plus seamless **FFmpeg** fallback for `.webm`, `.mkv`, `.avi`, Linux (`VA-API`), and macOS (`VideoToolbox`).
- **30 Real-Time 60 FPS GPU Transitions:** Lazy-compiled WGSL shaders with LRU pipeline caching across Classic, Geometric, Fluid & Optical, 3D & Physical, and Stylized categories, plus `Random (All 30)` and live desktop preview.
- **Playlists, Auto-Copy & Multi-Select:** Imported/dropped wallpapers are copied safely into Vellum's managed folder with deduplication. Organize multi-selected items into playlists and switch active playlists directly from the UI or the custom dark System Tray flyout.
- **Smart Auto-Pause & Multi-Monitor:** Automatically pauses on fullscreen games/apps, screen lock, or battery power (tearing down decoders after 12s for 0% gaming overhead). Supports `Same`, `Per-Monitor`, and `Span` layouts.
- **Custom Dark System Tray & Bilingual UI:** Per-pixel-alpha dark layered tray menu on Windows, global & per-wallpaper shortcuts with conflict detection, and English / Indonesian language toggle.

### Release Packages Included
- **Windows (x64 & x86):** Inno Setup (`-setup.exe`), Windows Installer (`.msi`), Standalone (`_portable.exe`), and Portable Archive (`_portable.zip`)
- **Linux (x86_64):** Universal `.AppImage`, Debian/Ubuntu `.deb`, Fedora/RHEL `.rpm`, and Portable `.tar.gz`
- **macOS (Apple Silicon, Intel & Universal):** `.dmg` disk images, Universal `.pkg` installer, and Portable `.zip`
- **Checksums:** `SHA256SUMS.txt`

> **macOS First Launch:** Community builds are ad-hoc signed. On first open, right-click `Vellum.app` → **Open**, or run `xattr -cr /Applications/Vellum.app`.
