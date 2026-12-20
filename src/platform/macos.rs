use super::{AttachmentMode, AutoPauseReason, DesktopAttachment, DesktopLayout, MonitorInfo};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{c_char, c_void};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGGetActiveDisplayList(
        max_displays: u32,
        active_displays: *mut u32,
        display_count: *mut u32,
    ) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGDisplayPixelsWide(display: u32) -> usize;
    fn CGDisplayPixelsHigh(display: u32) -> usize;
}

#[link(name = "objc")]
extern "C" {
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
}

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
            if let Ok(pid) = contents.trim().parse::<i32>() {
                extern "C" {
                    fn kill(pid: i32, sig: i32) -> i32;
                }
                if pid > 0 && unsafe { kill(pid, 0) } == 0 {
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

pub fn init_dpi_awareness() {}

pub fn raw_window_id(window: &winit::window::Window) -> isize {
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::AppKit(appkit) = handle.as_raw() {
            return appkit.ns_view.as_ptr() as isize;
        }
    }
    0
}

pub fn detect_desktop_layout() -> DesktopLayout {
    unsafe {
        let mut display_ids = [0u32; 16];
        let mut count: u32 = 0;
        if CGGetActiveDisplayList(
            display_ids.len() as u32,
            display_ids.as_mut_ptr(),
            &mut count,
        ) != 0
            || count == 0
        {
            return DesktopLayout::fallback();
        }

        let main_id = CGMainDisplayID();
        let mut monitors: Vec<MonitorInfo> = Vec::with_capacity(count as usize);

        for &did in &display_ids[..count as usize] {
            let b = CGDisplayBounds(did);
            let pw = CGDisplayPixelsWide(did).max(1) as u32;
            let ph = CGDisplayPixelsHigh(did).max(1) as u32;
            let width = (b.size.width.round() as u32).max(1);
            let height = (b.size.height.round() as u32).max(1);
            let is_primary = did == main_id;
            monitors.push(MonitorInfo {
                id: format!("CGDISPLAY_{did}"),
                name: format!("{}x{}", pw, ph),
                x: b.origin.x.round() as i32,
                y: b.origin.y.round() as i32,
                width,
                height,
                rel_x: 0,
                rel_y: 0,
                is_primary,
            });
        }

        if monitors.is_empty() {
            return DesktopLayout::fallback();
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
            let px_label = m.name.clone();
            m.name = if m.is_primary {
                format!("Display {} ({px_label}, Primary)", i + 1)
            } else {
                format!("Display {} ({px_label})", i + 1)
            };
        }

        DesktopLayout {
            virtual_x: vx,
            virtual_y: vy,
            virtual_width: (max_x - vx).max(1) as u32,
            virtual_height: (max_y - vy).max(1) as u32,
            monitors,
        }
    }
}

pub fn attach_wallpaper_window(
    window: &winit::window::Window,
    layout: &DesktopLayout,
) -> Result<DesktopAttachment, String> {
    let view_ptr = raw_window_id(window) as *mut c_void;
    if !view_ptr.is_null() {
        unsafe {
            let msg_get_ptr: unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_set_isize: unsafe extern "C" fn(*mut c_void, *const c_void, isize) =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_set_usize: unsafe extern "C" fn(*mut c_void, *const c_void, usize) =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_set_bool: unsafe extern "C" fn(*mut c_void, *const c_void, i8) =
                std::mem::transmute(objc_msgSend as *const ());

            let sel_window = sel_registerName(c"window".as_ptr());
            let ns_window = msg_get_ptr(view_ptr, sel_window);
            if !ns_window.is_null() {
                // kCGDesktopWindowLevel = -2147483623 (places surface cleanly behind macOS Desktop icons)
                let sel_level = sel_registerName(c"setLevel:".as_ptr());
                msg_set_isize(ns_window, sel_level, -2_147_483_623);

                // NSWindowCollectionBehaviorCanJoinAllSpaces (1<<0) | Stationary (1<<4) | IgnoresCycle (1<<6)
                let sel_behavior = sel_registerName(c"setCollectionBehavior:".as_ptr());
                msg_set_usize(ns_window, sel_behavior, (1 << 0) | (1 << 4) | (1 << 6));

                // Let desktop clicks pass through to Finder icons
                let sel_mouse = sel_registerName(c"setIgnoresMouseEvents:".as_ptr());
                msg_set_bool(ns_window, sel_mouse, 1);

                let sel_shadow = sel_registerName(c"setHasShadow:".as_ptr());
                msg_set_bool(ns_window, sel_shadow, 0);
            }
        }
    }

    let _ = window.request_inner_size(winit::dpi::LogicalSize::new(
        layout.virtual_width,
        layout.virtual_height,
    ));
    window.set_outer_position(winit::dpi::LogicalPosition::new(
        layout.virtual_x,
        layout.virtual_y,
    ));
    window.set_visible(true);

    Ok(DesktopAttachment {
        host_handle: view_ptr as isize,
        mode: AttachmentMode::MacOsDesktop,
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
    Command::new("pmset")
        .args(["-g", "batt"])
        .output()
        .ok()
        .is_some_and(|out| String::from_utf8_lossy(&out.stdout).contains("Battery Power"))
}

fn is_screen_locked() -> bool {
    Command::new("ioreg")
        .args(["-n", "Root", "-d1"])
        .output()
        .ok()
        .is_some_and(|out| {
            String::from_utf8_lossy(&out.stdout).contains("\"CGSSessionScreenIsLocked\" = Yes")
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

fn launch_agent_plist_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| {
        h.join("Library")
            .join("LaunchAgents")
            .join("com.vellum.wallpaper.plist")
    })
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let path = launch_agent_plist_path()
        .ok_or_else(|| "Could not resolve macOS LaunchAgents directory".to_string())?;
    if enabled {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.vellum.wallpaper</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
            exe.display()
        );
        fs::write(&path, plist).map_err(|e| e.to_string())
    } else {
        let _ = fs::remove_file(&path);
        Ok(())
    }
}

pub fn is_autostart_enabled() -> bool {
    launch_agent_plist_path().is_some_and(|p| p.exists())
}

pub fn configure_background_command(_cmd: &mut Command) {}

pub fn preferred_ffmpeg_hwaccel() -> &'static str {
    "videotoolbox"
}

pub fn open_folder(path: &Path) {
    let _ = Command::new("open").arg(path).spawn();
}

pub fn focus_settings_window() -> bool {
    Command::new("osascript")
        .args([
            "-e",
            "tell application \"System Events\" to set frontmost of first process whose name is \"vellum\" to true",
        ])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn trim_process_memory() {
    extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
    }
    unsafe {
        let _ = malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

pub fn pump_os_events() {}
