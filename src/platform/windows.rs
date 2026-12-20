use super::{AttachmentMode, AutoPauseReason, DesktopAttachment, DesktopLayout, MonitorInfo};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, RECT,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFOEXW,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_ACCESS_FLAGS,
    DESKTOP_CONTROL_FLAGS, UOI_NAME,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize, CREATE_NO_WINDOW,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetForegroundWindow, GetParent,
    GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, SendMessageTimeoutW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, LWA_ALPHA, SMTO_NORMAL, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_RESTORE, SW_SHOWNOACTIVATE, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME, WS_VISIBLE,
};

const RUN_REG_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE_NAME: PCWSTR = w!("Vellum");
const MUTEX_NAME: PCWSTR = w!("Local\\VellumWallpaperDaemonMutex_v1");

pub struct SingleInstanceInner {
    handle: HANDLE,
}

impl SingleInstanceInner {
    pub fn try_acquire() -> Option<Self> {
        unsafe {
            let handle = CreateMutexW(None, false, MUTEX_NAME).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }
}

impl Drop for SingleInstanceInner {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

pub fn init_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn raw_window_id(window: &winit::window::Window) -> isize {
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            return win32.hwnd.get();
        }
    }
    0
}

pub fn detect_desktop_layout() -> DesktopLayout {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as u32;
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as u32;

        let mut monitors: Vec<MonitorInfo> = Vec::new();
        let data_ptr = &mut monitors as *mut Vec<MonitorInfo>;

        unsafe extern "system" fn enum_proc(
            hmonitor: HMONITOR,
            _hdc: HDC,
            _rect: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let list = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut _).as_bool() {
                let r = info.monitorInfo.rcMonitor;
                let width = (r.right - r.left).max(1) as u32;
                let height = (r.bottom - r.top).max(1) as u32;
                let nul_pos = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                let raw_name = String::from_utf16_lossy(&info.szDevice[..nul_pos]);
                let is_primary = (info.monitorInfo.dwFlags & 1) != 0; // MONITORINFOF_PRIMARY = 1
                let idx = list.len() + 1;
                list.push(MonitorInfo {
                    id: if raw_name.is_empty() {
                        format!("DISPLAY{}", idx)
                    } else {
                        raw_name
                    },
                    name: String::new(),
                    x: r.left,
                    y: r.top,
                    width,
                    height,
                    rel_x: 0,
                    rel_y: 0,
                    is_primary,
                });
            }
            BOOL(1)
        }

        let _ = EnumDisplayMonitors(HDC::default(), None, Some(enum_proc), LPARAM(data_ptr as isize));

        if monitors.is_empty() {
            return DesktopLayout::fallback();
        }

        // Sort primary monitor first, then left-to-right, top-to-bottom.
        monitors.sort_by(|a, b| {
            b.is_primary
                .cmp(&a.is_primary)
                .then_with(|| a.x.cmp(&b.x))
                .then_with(|| a.y.cmp(&b.y))
        });

        for (i, m) in monitors.iter_mut().enumerate() {
            m.rel_x = (m.x - vx).max(0) as u32;
            m.rel_y = (m.y - vy).max(0) as u32;
            m.name = if m.is_primary {
                format!("Display {} ({}x{}, Primary)", i + 1, m.width, m.height)
            } else {
                format!("Display {} ({}x{})", i + 1, m.width, m.height)
            };
        }

        DesktopLayout {
            virtual_x: vx,
            virtual_y: vy,
            virtual_width: vw,
            virtual_height: vh,
            monitors,
        }
    }
}

/// Discover the desktop host window for both Windows 10 / 11 <= 23H2 and Windows 11 24H2/25H2+.
fn find_desktop_host() -> Result<(HWND, Option<HWND>, AttachmentMode), String> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null())
            .map_err(|e| format!("Progman window not found: {e}"))?;
        if progman.0.is_null() {
            return Err("Progman HWND is null".to_string());
        }

        // Trigger Explorer to spawn the background WorkerW behind desktop icons.
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0x0000_000D),
            LPARAM(0x0000_0001),
            SMTO_NORMAL,
            1000,
            Some(&mut result),
        );

        // 1. Check classic Windows 10 / 11 <= 23H2 hierarchy first:
        //    Top-level WorkerW containing SHELLDLL_DefView -> sibling WorkerW behind it.
        let mut classic_workerw = HWND::default();
        unsafe extern "system" fn find_classic_workerw(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if let Ok(defview) =
                FindWindowExW(hwnd, HWND::default(), w!("SHELLDLL_DefView"), PCWSTR::null())
            {
                if !defview.0.is_null() {
                    if let Ok(workerw) =
                        FindWindowExW(HWND::default(), hwnd, w!("WorkerW"), PCWSTR::null())
                    {
                        if !workerw.0.is_null() {
                            *(lparam.0 as *mut HWND) = workerw;
                            return BOOL(0);
                        }
                    }
                }
            }
            BOOL(1)
        }

        let _ = EnumWindows(
            Some(find_classic_workerw),
            LPARAM(&mut classic_workerw as *mut HWND as isize),
        );

        if !classic_workerw.0.is_null() {
            return Ok((classic_workerw, None, AttachmentMode::WindowsClassicWorkerW));
        }

        // 2. Windows 11 24H2 / 25H2+ raised desktop hierarchy:
        //    SHELLDLL_DefView and WorkerW are both direct children of Progman.
        //    Attach directly to Progman and place our window immediately behind SHELLDLL_DefView
        //    (and in front of the background WorkerW).
        let defview_in_progman =
            FindWindowExW(progman, HWND::default(), w!("SHELLDLL_DefView"), PCWSTR::null()).ok();

        if let Some(defview) = defview_in_progman {
            if !defview.0.is_null() {
                return Ok((
                    progman,
                    Some(defview),
                    AttachmentMode::Windows11RaisedDesktop,
                ));
            }
        }

        // Fallback: retry classic 0x052C with 0,0
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            1000,
            Some(&mut result),
        );
        let _ = EnumWindows(
            Some(find_classic_workerw),
            LPARAM(&mut classic_workerw as *mut HWND as isize),
        );
        if !classic_workerw.0.is_null() {
            return Ok((classic_workerw, None, AttachmentMode::WindowsClassicWorkerW));
        }

        Ok((progman, None, AttachmentMode::Windows11RaisedDesktop))
    }
}

pub fn attach_wallpaper_window(
    window: &winit::window::Window,
    layout: &DesktopLayout,
) -> Result<DesktopAttachment, String> {
    let hwnd_raw = raw_window_id(window);
    if hwnd_raw == 0 {
        return Err("Invalid Win32 HWND".to_string());
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    let (host, z_after, mode) = find_desktop_host()?;

    unsafe {
        // Convert to a borderless, non-activating child window so clicks go to desktop icons.
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let remove_style = (WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_BORDER).0 as isize;
        let add_style = (WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN).0 as isize;
        let new_style = (style & !remove_style) | add_style;
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let remove_ex = WS_EX_APPWINDOW.0 as isize;
        let mut add_ex = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT).0 as isize;
        // On Windows 11 24H2/25H2+ Raised Desktop, Progman uses WS_EX_NOREDIRECTIONBITMAP.
        // A child window MUST have WS_EX_LAYERED + LWA_ALPHA(255) set BEFORE SetParent so DWM
        // creates a visual surface and composites it between SHELLDLL_DefView and WorkerW.
        if mode == AttachmentMode::Windows11RaisedDesktop {
            add_ex |= WS_EX_LAYERED.0 as isize;
        }
        let new_ex = (ex_style & !remove_ex) | add_ex;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);

        if mode == AttachmentMode::Windows11RaisedDesktop {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }

        let _ = SetParent(hwnd, host);

        let insert_after = z_after.unwrap_or(HWND::default());
        let _ = SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            layout.virtual_width as i32,
            layout.virtual_height as i32,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }

    log::info!(
        "Attached wallpaper window {:?} to desktop host {:?} (mode={:?}, size={}x{})",
        hwnd,
        host,
        mode,
        layout.virtual_width,
        layout.virtual_height
    );

    Ok(DesktopAttachment {
        host_handle: host.0 as isize,
        mode,
    })
}

pub fn ensure_wallpaper_attached(
    window: &winit::window::Window,
    attachment: &mut DesktopAttachment,
    layout: &DesktopLayout,
) -> bool {
    let hwnd_raw = raw_window_id(window);
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let host = HWND(attachment.host_handle as *mut _);
        let current_parent = GetParent(hwnd).unwrap_or_default();
        let host_valid = !host.0.is_null() && IsWindow(host).as_bool();
        let still_attached = host_valid && current_parent == host;

        if !still_attached {
            log::warn!("Desktop host changed or Explorer restarted; re-attaching wallpaper window");
            if let Ok(new_att) = attach_wallpaper_window(window, layout) {
                *attachment = new_att;
                return true;
            }
            return false;
        }

        // Ensure z-order stays behind SHELLDLL_DefView on Windows 11 24H2+ and size matches layout.
        // Only issue SetWindowPos when z-order or geometry actually drifted so DWM stays idle.
        if attachment.mode == AttachmentMode::Windows11RaisedDesktop {
            if let Ok(defview) =
                FindWindowExW(host, HWND::default(), w!("SHELLDLL_DefView"), PCWSTR::null())
            {
                if !defview.0.is_null() {
                    let prev_sibling = GetWindow(hwnd, GW_HWNDPREV).unwrap_or_default();
                    let mut wrect = RECT::default();
                    let size_ok = GetWindowRect(hwnd, &mut wrect).is_ok()
                        && (wrect.right - wrect.left) == layout.virtual_width as i32
                        && (wrect.bottom - wrect.top) == layout.virtual_height as i32;
                    if prev_sibling != defview || !size_ok {
                        let _ = SetWindowPos(
                            hwnd,
                            defview,
                            0,
                            0,
                            layout.virtual_width as i32,
                            layout.virtual_height as i32,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                }
            }
        }
        true
    }
}

fn is_screen_locked() -> bool {
    unsafe {
        // DESKTOP_READOBJECTS = 0x0001
        let desk = OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(0x0001),
        );
        let Ok(hdesk) = desk else {
            // When locked or on UAC secure desktop, OpenInputDesktop fails.
            return true;
        };
        let mut buf = [0u16; 128];
        let mut needed: u32 = 0;
        let ok = GetUserObjectInformationW(
            HANDLE(hdesk.0),
            UOI_NAME,
            Some(buf.as_mut_ptr() as *mut _),
            (buf.len() * 2) as u32,
            Some(&mut needed),
        );
        let _ = CloseDesktop(hdesk);
        if ok.is_err() {
            return true;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let name = String::from_utf16_lossy(&buf[..len]);
        !name.eq_ignore_ascii_case("Default")
    }
}

fn is_on_battery_or_saver() -> bool {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() {
            // ACLineStatus == 0 => offline (battery), SystemStatusFlag == 1 => battery saver on
            return status.ACLineStatus == 0 || status.SystemStatusFlag == 1;
        }
        false
    }
}

fn is_fullscreen_app_active(wallpaper_hwnd: isize) -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_BUSY
                || state == QUNS_RUNNING_D3D_FULL_SCREEN
                || state == QUNS_PRESENTATION_MODE
            {
                return true;
            }
        }

        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg.0 as isize == wallpaper_hwnd {
            return false;
        }
        if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }

        // Ignore Windows desktop/shell windows
        let mut cls = [0u16; 128];
        let len = GetClassNameW(fg, &mut cls) as usize;
        if len > 0 {
            let class_name = String::from_utf16_lossy(&cls[..len]);
            if matches!(
                class_name.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "NotifyIconOverflowWindow"
                    | "Windows.UI.Core.CoreWindow"
            ) {
                return false;
            }
        }

        // Ignore standard maximized desktop windows with a title bar (e.g. when taskbar is auto-hidden)
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        if IsZoomed(fg).as_bool() && (style & WS_CAPTION.0) == WS_CAPTION.0 {
            return false;
        }

        let mut wrect = RECT::default();
        if GetWindowRect(fg, &mut wrect).is_err() {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut minfo = MONITORINFOEXW::default();
        minfo.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmon, &mut minfo.monitorInfo as *mut _).as_bool() {
            return false;
        }
        let mrect = minfo.monitorInfo.rcMonitor;

        // Consider fullscreen if foreground window covers the entire monitor rectangle (within 2px tolerance).
        wrect.left <= mrect.left + 2
            && wrect.top <= mrect.top + 2
            && wrect.right >= mrect.right - 2
            && wrect.bottom >= mrect.bottom - 2
    }
}

pub fn check_auto_pause(
    pause_on_fullscreen: bool,
    pause_on_lock: bool,
    pause_on_battery: bool,
    wallpaper_hwnd: isize,
) -> Option<AutoPauseReason> {
    if pause_on_lock && is_screen_locked() {
        return Some(AutoPauseReason::ScreenLocked);
    }
    if pause_on_battery && is_on_battery_or_saver() {
        return Some(AutoPauseReason::OnBattery);
    }
    if pause_on_fullscreen && is_fullscreen_app_active(wallpaper_hwnd) {
        return Some(AutoPauseReason::FullscreenApp);
    }
    None
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            RUN_REG_KEY,
            0,
            KEY_WRITE,
            &mut hkey,
        );
        if status.is_err() {
            return Err(format!("Failed to open HKCU Run registry key: {status:?}"));
        }

        let res = if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Failed to resolve executable path: {e}"))?;
            let value = format!("\"{}\"", exe.display());
            let wide = to_wide_null(OsStr::new(&value));
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, RUN_VALUE_NAME, 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("Failed to write autostart value: {e}"))
        } else {
            let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        res
    }
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_REG_KEY, 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let mut len: u32 = 0;
        let exists =
            RegQueryValueExW(hkey, RUN_VALUE_NAME, None, None, None, Some(&mut len)).is_ok()
                && len > 0;
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn configure_background_command(cmd: &mut Command) {
    cmd.creation_flags(CREATE_NO_WINDOW.0);
}

pub fn preferred_ffmpeg_hwaccel() -> &'static str {
    "d3d11va"
}

pub fn open_folder(path: &Path) {
    let mut cmd = Command::new("explorer.exe");
    cmd.arg(path);
    let _ = cmd.spawn();
}

pub fn focus_settings_window() -> bool {
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), w!("Vellum")) {
            if !hwnd.0.is_null() && IsWindow(hwnd).as_bool() {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);
                return true;
            }
        }
        false
    }
}

pub fn trim_process_memory() {
    unsafe {
        // Documented Win32 API: passing (-1, -1) asks Windows to trim unused working-set pages.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn pump_os_events() {}
