use super::{AttachmentMode, AutoPauseReason, DesktopAttachment, DesktopLayout, MonitorInfo};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct SingleInstanceInner {
    lock_path: PathBuf,
    _file: File,
}

impl SingleInstanceInner {
    pub fn try_acquire() -> Option<Self> {
        let dir = super::cache_dir();
        let _ = fs::create_dir_all(&dir);
        let lock_path = dir.join("vellum.pid");
        if let Ok(contents) = fs::read_to_string(&lock_path) {
            if let Ok(pid) = contents.trim().parse::<u32>() {
                if Path::new(&format!("/proc/{pid}")).exists() {
                    return None;
                }
            }
        }
        let file = File::create(&lock_path).ok()?;
        let _ = fs::write(&lock_path, format!("{}", std::process::id()));
        Some(Self {
            lock_path,
            _file: file,
        })
    }
}

impl Drop for SingleInstanceInner {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

pub fn init_dpi_awareness() {
    // Initialize GTK3 once on Linux so `tray-icon` (libappindicator3) initializes cleanly.
    let _ = gtk::init();
}

pub fn raw_window_id(window: &winit::window::Window) -> isize {
    if let Ok(handle) = window.window_handle() {
        match handle.as_raw() {
            RawWindowHandle::Xlib(x) => return x.window as isize,
            RawWindowHandle::Xcb(x) => return x.window.get() as isize,
            _ => {}
        }
    }
    0
}

/// Parse `xrandr --current` output for connected display geometries (works on X11 & XWayland).
fn parse_xrandr_layout(output: &str) -> Option<DesktopLayout> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();

    for line in output.lines() {
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };
        if state != "connected" {
            continue;
        }
        let mut is_primary = false;
        let mut geom_token: Option<&str> = None;
        for tok in parts {
            if tok == "primary" {
                is_primary = true;
            } else if tok.contains('x') && tok.contains('+') {
                geom_token = Some(tok);
                break;
            }
        }
        let Some(geom) = geom_token else { continue };
        let mut plus = geom.split('+');
        let Some(wh) = plus.next() else { continue };
        let (Some(xs), Some(ys)) = (plus.next(), plus.next()) else {
            continue;
        };
        let Some((ws, hs)) = wh.split_once('x') else {
            continue;
        };
        let (Ok(w), Ok(h), Ok(x), Ok(y)) = (
            ws.parse::<u32>(),
            hs.parse::<u32>(),
            xs.parse::<i32>(),
            ys.parse::<i32>(),
        ) else {
            continue;
        };
        if w == 0 || h == 0 {
            continue;
        }
        monitors.push(MonitorInfo {
            id: name.to_string(),
            name: String::new(),
            x,
            y,
            width: w,
            height: h,
            rel_x: 0,
            rel_y: 0,
            is_primary,
        });
    }

    if monitors.is_empty() {
        return None;
    }

    if !monitors.iter().any(|m| m.is_primary) {
        monitors[0].is_primary = true;
    }
    monitors.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.y.cmp(&b.y))
    });

    let vx = monitors.iter().map(|m| m.x).min().unwrap_or(0);
    let vy = monitors.iter().map(|m| m.y).min().unwrap_or(0);
    let max_x = monitors
        .iter()
        .map(|m| m.x + m.width as i32)
        .max()
        .unwrap_or(1920);
    let max_y = monitors
        .iter()
        .map(|m| m.y + m.height as i32)
        .max()
        .unwrap_or(1080);

    for (i, m) in monitors.iter_mut().enumerate() {
        m.rel_x = (m.x - vx).max(0) as u32;
        m.rel_y = (m.y - vy).max(0) as u32;
        m.name = if m.is_primary {
            format!("{} ({}x{}, Primary)", m.id, m.width, m.height)
        } else {
            format!("Display {} — {} ({}x{})", i + 1, m.id, m.width, m.height)
        };
    }

    Some(DesktopLayout {
        virtual_x: vx,
        virtual_y: vy,
        virtual_width: (max_x - vx).max(1) as u32,
        virtual_height: (max_y - vy).max(1) as u32,
        monitors,
    })
}

pub fn detect_desktop_layout() -> DesktopLayout {
    if let Ok(out) = Command::new("xrandr").arg("--current").output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(layout) = parse_xrandr_layout(&text) {
                return layout;
            }
        }
    }
    DesktopLayout::fallback()
}

pub fn attach_wallpaper_window(
    window: &winit::window::Window,
    layout: &DesktopLayout,
) -> Result<DesktopAttachment, String> {
    let xid = raw_window_id(window);
    if xid != 0 {
        let id_str = format!("{xid}");
        // Pin behind desktop icons on EWMH-compliant X11 WMs (GNOME/KDE/XFCE/MATE/i3/Openbox).
        let _ = Command::new("xprop")
            .args([
                "-id",
                &id_str,
                "-f",
                "_NET_WM_WINDOW_TYPE",
                "32a",
                "-set",
                "_NET_WM_WINDOW_TYPE",
                "_NET_WM_WINDOW_TYPE_DESKTOP",
            ])
            .status();
        let _ = Command::new("xprop")
            .args([
                "-id",
                &id_str,
                "-f",
                "_NET_WM_STATE",
                "32a",
                "-set",
                "_NET_WM_STATE",
                "_NET_WM_STATE_BELOW,_NET_WM_STATE_STICKY,_NET_WM_STATE_SKIP_TASKBAR,_NET_WM_STATE_SKIP_PAGER",
            ])
            .status();
    }
    let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(
        layout.virtual_width,
        layout.virtual_height,
    ));
    window.set_outer_position(winit::dpi::PhysicalPosition::new(
        layout.virtual_x,
        layout.virtual_y,
    ));
    window.set_visible(true);

    Ok(DesktopAttachment {
        host_handle: xid,
        mode: AttachmentMode::LinuxDesktop,
    })
}

pub fn ensure_wallpaper_attached(
    _window: &winit::window::Window,
    _attachment: &mut DesktopAttachment,
    _layout: &DesktopLayout,
) -> bool {
    true
}

fn is_on_battery() -> bool {
    if let Ok(entries) = fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(kind) = fs::read_to_string(p.join("type")) {
                if kind.trim().eq_ignore_ascii_case("Battery") {
                    if let Ok(status) = fs::read_to_string(p.join("status")) {
                        if status.trim().eq_ignore_ascii_case("Discharging") {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

fn is_screen_locked() -> bool {
    Command::new("loginctl")
        .args(["show-session", "auto", "-p", "LockedHint", "--value"])
        .output()
        .ok()
        .is_some_and(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .eq_ignore_ascii_case("yes")
        })
}

pub fn check_auto_pause(
    _pause_on_fullscreen: bool,
    pause_on_lock: bool,
    pause_on_battery: bool,
    _wallpaper_hwnd: isize,
) -> Option<AutoPauseReason> {
    if pause_on_lock && is_screen_locked() {
        return Some(AutoPauseReason::ScreenLocked);
    }
    if pause_on_battery && is_on_battery() {
        return Some(AutoPauseReason::OnBattery);
    }
    None
}

fn autostart_desktop_path() -> Option<PathBuf> {
    dirs::config_dir().map(|c| c.join("autostart").join("vellum.desktop"))
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let path = autostart_desktop_path()
        .ok_or_else(|| "Could not resolve XDG autostart directory".to_string())?;
    if enabled {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=Vellum\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        fs::write(&path, content).map_err(|e| e.to_string())
    } else {
        let _ = fs::remove_file(&path);
        Ok(())
    }
}

pub fn is_autostart_enabled() -> bool {
    autostart_desktop_path().is_some_and(|p| p.exists())
}

pub fn configure_background_command(_cmd: &mut Command) {}

pub fn preferred_ffmpeg_hwaccel() -> &'static str {
    "vaapi"
}

pub fn open_folder(path: &Path) {
    let _ = Command::new("xdg-open").arg(path).spawn();
}

pub fn focus_settings_window() -> bool {
    if Command::new("wmctrl")
        .args(["-a", "Vellum"])
        .status()
        .is_ok_and(|s| s.success())
    {
        return true;
    }
    Command::new("xdotool")
        .args(["search", "--name", "^Vellum$", "windowactivate"])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn trim_process_memory() {
    #[cfg(target_env = "gnu")]
    {
        extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        unsafe {
            let _ = malloc_trim(0);
        }
    }
}

pub fn pump_os_events() {
    if gtk::is_initialized_main_thread() {
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xrandr_multi_monitor_output() {
        let sample = "\
Screen 0: minimum 320 x 200, current 3840 x 1080, maximum 16384 x 16384
DP-1 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 527mm x 296mm
   1920x1080     60.00*+
HDMI-1 connected 1920x1080+1920+0 (normal left inverted right x axis y axis) 527mm x 296mm
DP-2 disconnected (normal left inverted right x axis y axis)
";
        let layout = parse_xrandr_layout(sample).expect("should parse xrandr");
        assert_eq!(layout.virtual_width, 3840);
        assert_eq!(layout.virtual_height, 1080);
        assert_eq!(layout.monitors.len(), 2);
        assert_eq!(layout.monitors[0].id, "DP-1");
        assert!(layout.monitors[0].is_primary);
        assert_eq!(layout.monitors[1].rel_x, 1920);
    }
}
