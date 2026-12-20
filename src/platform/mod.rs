use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as imp;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
compile_error!("Vellum supports Windows, Linux, and macOS.");

/// Physical monitor geometry in virtual desktop coordinates.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitorInfo {
    /// Stable identifier (e.g. `\\.\DISPLAY1` on Windows, `DP-1` on Linux).
    pub id: String,
    /// Human-friendly display label.
    pub name: String,
    /// X coordinate in virtual screen space.
    pub x: i32,
    /// Y coordinate in virtual screen space.
    pub y: i32,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// X offset relative to the virtual desktop's top-left corner.
    pub rel_x: u32,
    /// Y offset relative to the virtual desktop's top-left corner.
    pub rel_y: u32,
    /// Whether this is the primary monitor.
    pub is_primary: bool,
}

/// Complete virtual desktop geometry covering all connected monitors.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesktopLayout {
    pub virtual_x: i32,
    pub virtual_y: i32,
    pub virtual_width: u32,
    pub virtual_height: u32,
    pub monitors: Vec<MonitorInfo>,
}

impl DesktopLayout {
    pub fn fallback() -> Self {
        Self {
            virtual_x: 0,
            virtual_y: 0,
            virtual_width: 1920,
            virtual_height: 1080,
            monitors: vec![MonitorInfo {
                id: "DISPLAY0".to_string(),
                name: "Primary Display".to_string(),
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                rel_x: 0,
                rel_y: 0,
                is_primary: true,
            }],
        }
    }
}

/// Reasons why playback may be automatically paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoPauseReason {
    FullscreenApp,
    ScreenLocked,
    OnBattery,
}

/// Opaque handle returned after attaching the wallpaper window to the desktop.
#[derive(Debug, Clone, Copy, Default)]
#[allow(dead_code)]
pub struct DesktopAttachment {
    pub host_handle: isize,
    pub mode: AttachmentMode,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AttachmentMode {
    #[default]
    None,
    /// Classic Windows 10 / 11 <= 23H2 sibling WorkerW.
    WindowsClassicWorkerW,
    /// Windows 11 24H2+ raised desktop (child of Progman behind SHELLDLL_DefView).
    Windows11RaisedDesktop,
    /// Linux Wayland layer-shell / X11 root fallback.
    LinuxDesktop,
    /// macOS desktop window level (`kCGDesktopWindowLevel`).
    MacOsDesktop,
}

/// Ensures only one Vellum daemon runs per user session.
pub struct SingleInstanceGuard {
    _inner: imp::SingleInstanceInner,
}

impl SingleInstanceGuard {
    pub fn try_acquire() -> Option<Self> {
        imp::SingleInstanceInner::try_acquire().map(|_inner| Self { _inner })
    }
}

/// Detect whether portable mode is enabled (either `portable.flag` or `config.toml` next to executable).
pub fn is_portable_mode() -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable.flag").exists() || dir.join("config.toml").exists() {
                return true;
            }
        }
    }
    false
}

/// Returns the root directory for Vellum configuration and runtime files.
pub fn config_dir() -> PathBuf {
    if is_portable_mode() {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.to_path_buf();
            }
        }
    }
    if let Some(base) = dirs::config_dir() {
        base.join("Vellum")
    } else {
        PathBuf::from(".")
    }
}

/// Returns the cache directory (thumbnails, runtime state).
pub fn cache_dir() -> PathBuf {
    if is_portable_mode() {
        return config_dir().join("cache");
    }
    if let Some(base) = dirs::cache_dir() {
        base.join("Vellum")
    } else {
        config_dir().join("cache")
    }
}

/// Returns Vellum's managed wallpapers folder where imported images and videos are copied.
pub fn wallpapers_dir() -> PathBuf {
    config_dir().join("wallpapers")
}

/// Detect all active monitors and virtual desktop geometry.
pub fn detect_desktop_layout() -> DesktopLayout {
    imp::detect_desktop_layout()
}

/// Attach a native wallpaper window behind desktop icons covering the full virtual desktop.
pub fn attach_wallpaper_window(
    window: &winit::window::Window,
    layout: &DesktopLayout,
) -> Result<DesktopAttachment, String> {
    imp::attach_wallpaper_window(window, layout)
}

/// Verify the wallpaper window is still properly attached and sized; re-attach if Explorer restarted.
pub fn ensure_wallpaper_attached(
    window: &winit::window::Window,
    attachment: &mut DesktopAttachment,
    layout: &DesktopLayout,
) -> bool {
    imp::ensure_wallpaper_attached(window, attachment, layout)
}

/// Check system state (fullscreen apps, locked screen, battery) for auto-pause.
pub fn check_auto_pause(
    pause_on_fullscreen: bool,
    pause_on_lock: bool,
    pause_on_battery: bool,
    wallpaper_hwnd: isize,
) -> Option<AutoPauseReason> {
    imp::check_auto_pause(
        pause_on_fullscreen,
        pause_on_lock,
        pause_on_battery,
        wallpaper_hwnd,
    )
}

/// Enable or disable autostart on login.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    imp::set_autostart(enabled)
}

/// Query whether autostart on login is currently enabled.
pub fn is_autostart_enabled() -> bool {
    imp::is_autostart_enabled()
}

/// Configure a child process command so it does not flash a console window on Windows.
pub fn configure_background_command(cmd: &mut Command) {
    imp::configure_background_command(cmd);
}

/// Return the preferred FFmpeg hardware acceleration flag for this OS.
pub fn preferred_ffmpeg_hwaccel() -> &'static str {
    imp::preferred_ffmpeg_hwaccel()
}

/// Open a directory in the OS file manager.
pub fn open_folder(path: &Path) {
    imp::open_folder(path);
}

/// Return native window handle as `isize` (HWND on Windows, 0 on Wayland).
pub fn raw_window_id(window: &winit::window::Window) -> isize {
    imp::raw_window_id(window)
}

/// Initialize per-monitor DPI awareness early (Windows).
pub fn init_dpi_awareness() {
    imp::init_dpi_awareness();
}

/// Restore and focus an already-open Vellum Settings window if present.
pub fn focus_settings_window() -> bool {
    imp::focus_settings_window()
}

/// Hint the OS allocator / virtual memory manager to reclaim unused idle pages
/// (e.g., after rendering a static wallpaper or unloading video decoders on pause).
pub fn trim_process_memory() {
    imp::trim_process_memory();
}

/// Pump auxiliary OS toolkit events if required (e.g., GTK3 tray icon events on Linux).
pub fn pump_os_events() {
    imp::pump_os_events();
}
