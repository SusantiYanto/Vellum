#![cfg(target_os = "windows")]

use crate::config::{Language, Playlist};
use crate::daemon::tray::VELLUM_ICON_PNG;
use crate::i18n::Strings;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;
use std::sync::OnceLock;
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Rect, Stroke, Transform,
};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromPoint, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    LoadCursorW, RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, IDC_ARROW, IDC_HAND, MA_NOACTIVATE, MSG,
    SWP_NOACTIVATE, SWP_NOSIZE, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, ULW_ALPHA, WA_INACTIVE,
    WM_ACTIVATE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

const UI_MEDIUM_TTF: &[u8] = include_bytes!("../../assets/fonts/PlusJakartaSans-Medium.ttf");
const UI_SEMIBOLD_TTF: &[u8] = include_bytes!("../../assets/fonts/PlusJakartaSans-SemiBold.ttf");
const UI_MONO_TTF: &[u8] = include_bytes!("../../assets/fonts/DMMono-Regular.ttf");

// Swiss Minimalist Monochrome Dark palette — exact 1:1 match with JustClock.
const COL_CARD_BG: [u8; 4] = [24, 24, 28, 248];
const COL_CARD_BORDER: [u8; 4] = [54, 54, 64, 255];
const COL_CARD_SHEEN: [u8; 4] = [255, 255, 255, 16];
const COL_DIVIDER: [u8; 4] = [44, 44, 53, 255];
const COL_ROW_HOVER: [u8; 4] = [42, 42, 50, 255];
const COL_EXIT_HOVER_BG: [u8; 4] = [239, 68, 68, 36];
const COL_EXIT_HOVER_FG: [u8; 4] = [248, 113, 113, 255];
const COL_TEXT_PRIMARY: [u8; 4] = [244, 244, 246, 255];
const COL_TEXT_SECONDARY: [u8; 4] = [156, 156, 168, 255];
const COL_TEXT_MUTED: [u8; 4] = [116, 116, 128, 255];
const COL_ICON_DEFAULT: [u8; 4] = [180, 180, 192, 255];
const COL_ACCENT_FILL: [u8; 4] = [244, 244, 246, 255];
const COL_ACCENT_INK: [u8; 4] = [18, 18, 20, 255];
const COL_TOGGLE_OFF_BG: [u8; 4] = [40, 40, 48, 255];
const COL_TOGGLE_OFF_BORDER: [u8; 4] = [66, 66, 76, 255];
const COL_TOGGLE_OFF_KNOB: [u8; 4] = [142, 142, 154, 255];
const COL_STATUS_LIVE: [u8; 4] = [52, 211, 153, 255];
const COL_STATUS_PAUSED: [u8; 4] = [230, 179, 86, 255];
const COL_BADGE_BG: [u8; 4] = [38, 38, 46, 255];
const COL_SCROLL_TRACK: [u8; 4] = [255, 255, 255, 12];
const COL_SCROLL_THUMB: [u8; 4] = [255, 255, 255, 68];

const SHADOW_PAD: f32 = 14.0;
const CARD_RADIUS: f32 = 12.0;
const ROW_RADIUS: f32 = 7.0;
const CARD_PAD_X: f32 = 6.0;

const MAIN_W: f32 = 264.0;
const HEADER_H: f32 = 54.0;
const DIVIDER_H: f32 = 9.0;
const ROW_H: f32 = 34.0;
const BOTTOM_PAD: f32 = 6.0;

const SUB_W: f32 = 236.0;
const SUB_HEADER_H: f32 = 32.0;
const SUB_ROW_H: f32 = 32.0;
const SUB_MAX_VISIBLE_ROWS: usize = 10;
const SUB_BOTTOM_PAD: f32 = 6.0;
const SUB_GAP: f32 = 6.0;

#[derive(Debug, Clone)]
pub struct TrayMenuState {
    pub language: Language,
    pub active_wallpaper_name: String,
    pub total_wallpapers: usize,
    pub paused: bool,
    pub muted: bool,
    pub favorites_only: bool,
    pub open_shortcut: String,
    pub playlists: Vec<Playlist>,
    pub active_playlist_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayMenuAction {
    OpenSettings,
    NextWallpaper,
    PrevWallpaper,
    RandomWallpaper,
    SetActivePlaylist(Option<String>),
    TogglePause,
    ToggleMute,
    ToggleFavoritesOnly,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainItem {
    Open,
    Next,
    Prev,
    Random,
    ActivePlaylist,
    Pause,
    Mute,
    FavoritesOnly,
    Quit,
}

impl MainItem {
    const ALL: [Self; 9] = [
        Self::Open,
        Self::Next,
        Self::Prev,
        Self::Random,
        Self::ActivePlaylist,
        Self::Pause,
        Self::Mute,
        Self::FavoritesOnly,
        Self::Quit,
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|&x| x == self).unwrap_or(0)
    }

    fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }
}

struct MainLayout {
    card_w: f32,
    card_h: f32,
    dividers_y: [f32; 4],
    rows: [(MainItem, f32); 9],
}

impl MainLayout {
    fn compute() -> Self {
        let mut y = HEADER_H;
        let d0 = y + DIVIDER_H * 0.5;
        y += DIVIDER_H;

        let r_open = y;
        y += ROW_H;

        let d1 = y + DIVIDER_H * 0.5;
        y += DIVIDER_H;

        let r_next = y;
        y += ROW_H;
        let r_prev = y;
        y += ROW_H;
        let r_random = y;
        y += ROW_H;
        let r_playlist = y;
        y += ROW_H;

        let d2 = y + DIVIDER_H * 0.5;
        y += DIVIDER_H;

        let r_pause = y;
        y += ROW_H;
        let r_mute = y;
        y += ROW_H;
        let r_fav = y;
        y += ROW_H;

        let d3 = y + DIVIDER_H * 0.5;
        y += DIVIDER_H;

        let r_quit = y;
        y += ROW_H + BOTTOM_PAD;

        Self {
            card_w: MAIN_W,
            card_h: y,
            dividers_y: [d0, d1, d2, d3],
            rows: [
                (MainItem::Open, r_open),
                (MainItem::Next, r_next),
                (MainItem::Prev, r_prev),
                (MainItem::Random, r_random),
                (MainItem::ActivePlaylist, r_playlist),
                (MainItem::Pause, r_pause),
                (MainItem::Mute, r_mute),
                (MainItem::FavoritesOnly, r_fav),
                (MainItem::Quit, r_quit),
            ],
        }
    }

    fn hit_test(&self, lx: f32, ly: f32) -> Option<MainItem> {
        if lx < CARD_PAD_X || lx > self.card_w - CARD_PAD_X {
            return None;
        }
        for (item, ry) in self.rows {
            if ly >= ry && ly < ry + ROW_H {
                return Some(item);
            }
        }
        None
    }

    fn playlist_row_y(&self) -> f32 {
        self.rows[4].1
    }
}

struct SubLayout {
    card_w: f32,
    card_h: f32,
    list_top: f32,
    list_h: f32,
    max_scroll: f32,
}

impl SubLayout {
    fn compute(entry_count: usize) -> Self {
        let visible = entry_count.clamp(1, SUB_MAX_VISIBLE_ROWS);
        let list_h = visible as f32 * SUB_ROW_H;
        let total_h = entry_count as f32 * SUB_ROW_H;
        Self {
            card_w: SUB_W,
            card_h: SUB_HEADER_H + 4.0 + list_h + SUB_BOTTOM_PAD,
            list_top: SUB_HEADER_H + 4.0,
            list_h,
            max_scroll: (total_h - list_h).max(0.0),
        }
    }

    fn hit_test(&self, lx: f32, ly: f32, scroll_y: f32, entry_count: usize) -> Option<usize> {
        if lx < CARD_PAD_X
            || lx > self.card_w - CARD_PAD_X
            || ly < self.list_top
            || ly >= self.list_top + self.list_h
        {
            return None;
        }
        let rel = (ly - self.list_top) + scroll_y;
        if rel < 0.0 {
            return None;
        }
        let idx = (rel / SUB_ROW_H).floor() as usize;
        (idx < entry_count).then_some(idx)
    }
}

struct MenuFonts {
    medium: FontRef<'static>,
    semibold: FontRef<'static>,
    mono: FontRef<'static>,
}

impl MenuFonts {
    fn new() -> Self {
        Self {
            medium: FontRef::try_from_slice(UI_MEDIUM_TTF).expect("valid Medium TTF"),
            semibold: FontRef::try_from_slice(UI_SEMIBOLD_TTF).expect("valid SemiBold TTF"),
            mono: FontRef::try_from_slice(UI_MONO_TTF).expect("valid Mono TTF"),
        }
    }
}

struct ActiveMenuSession {
    state: TrayMenuState,
    dpi_scale: f32,
    main_layout: MainLayout,
    sub_layout: SubLayout,
    main_hwnd: HWND,
    sub_hwnd: HWND,
    main_x: i32,
    main_y: i32,
    sub_x: i32,
    sub_y: i32,
    sub_visible: bool,
    hovered_main: Option<MainItem>,
    hovered_sub: Option<usize>,
    sub_scroll_y: f32,
    tracking_main_leave: bool,
    tracking_sub_leave: bool,
    fonts: MenuFonts,
    result: Option<TrayMenuAction>,
    done: bool,
}

thread_local! {
    static MENU_SESSION: RefCell<Option<ActiveMenuSession>> = const { RefCell::new(None) };
    static MENU_CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
}

/// Show the custom monochrome Swiss dark tray popup menu at the cursor position.
pub fn show_modern_tray_menu(owner: HWND, state: &TrayMenuState) -> Option<TrayMenuAction> {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }

    let (work_left, work_top, work_right, work_bottom, dpi_scale) = monitor_work_and_dpi(pt);
    let main_layout = MainLayout::compute();
    // Submenu entries: index 0 = "All Wallpapers", index 1.. = user playlists
    let sub_entries = 1 + state.playlists.len();
    let sub_layout = SubLayout::compute(sub_entries);

    let main_win_w = ((main_layout.card_w + SHADOW_PAD * 2.0) * dpi_scale).round() as i32;
    let main_win_h = ((main_layout.card_h + SHADOW_PAD * 2.0) * dpi_scale).round() as i32;
    let sub_win_w = ((sub_layout.card_w + SHADOW_PAD * 2.0) * dpi_scale).round() as i32;
    let sub_win_h = ((sub_layout.card_h + SHADOW_PAD * 2.0) * dpi_scale).round() as i32;

    let pad_px = (SHADOW_PAD * dpi_scale).round() as i32;
    let card_w_px = (main_layout.card_w * dpi_scale).round() as i32;
    let card_h_px = (main_layout.card_h * dpi_scale).round() as i32;
    let sub_card_w_px = (sub_layout.card_w * dpi_scale).round() as i32;
    let sub_card_h_px = (sub_layout.card_h * dpi_scale).round() as i32;
    let gap_px = (SUB_GAP * dpi_scale).round() as i32;
    let margin_px = (8.0 * dpi_scale).round() as i32;

    let mut card_x = pt.x - card_w_px + (28.0 * dpi_scale).round() as i32;
    if card_x < work_left + margin_px {
        card_x = pt.x;
    }
    card_x = card_x.clamp(
        work_left + margin_px,
        (work_right - card_w_px - margin_px).max(work_left + margin_px),
    );

    let mut card_y = pt.y - card_h_px - (6.0 * dpi_scale).round() as i32;
    if card_y < work_top + margin_px {
        card_y = pt.y + (6.0 * dpi_scale).round() as i32;
    }
    card_y = card_y.clamp(
        work_top + margin_px,
        (work_bottom - card_h_px - margin_px).max(work_top + margin_px),
    );

    let left_sub_x = card_x - gap_px - sub_card_w_px;
    let right_sub_x = card_x + card_w_px + gap_px;
    let sub_card_x = if left_sub_x >= work_left + margin_px {
        left_sub_x
    } else if right_sub_x + sub_card_w_px <= work_right - margin_px {
        right_sub_x
    } else {
        left_sub_x.clamp(
            work_left + margin_px,
            (work_right - sub_card_w_px - margin_px).max(work_left + margin_px),
        )
    };

    let pl_y_px = (main_layout.playlist_row_y() * dpi_scale).round() as i32;
    let sub_card_y = (card_y + pl_y_px - (SUB_HEADER_H * dpi_scale).round() as i32).clamp(
        work_top + margin_px,
        (work_bottom - sub_card_h_px - margin_px).max(work_top + margin_px),
    );

    let main_x = card_x - pad_px;
    let main_y = card_y - pad_px;
    let sub_x = sub_card_x - pad_px;
    let sub_y = sub_card_y - pad_px;

    if !ensure_menu_window_classes() {
        return None;
    }

    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None) }
        .map(HINSTANCE::from)
        .unwrap_or_default();

    let main_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("VellumTrayMenuMain"),
            w!("Vellum Menu"),
            WS_POPUP,
            main_x,
            main_y,
            main_win_w,
            main_win_h,
            owner,
            None,
            hinstance,
            None,
        )
    }
    .ok()?;

    let sub_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("VellumTrayMenuSub"),
            w!("Vellum Playlists"),
            WS_POPUP,
            sub_x,
            sub_y,
            sub_win_w,
            sub_win_h,
            main_hwnd,
            None,
            hinstance,
            None,
        )
    }
    .unwrap_or_default();

    let session = ActiveMenuSession {
        state: state.clone(),
        dpi_scale,
        main_layout,
        sub_layout,
        main_hwnd,
        sub_hwnd,
        main_x,
        main_y,
        sub_x,
        sub_y,
        sub_visible: false,
        hovered_main: None,
        hovered_sub: None,
        sub_scroll_y: 0.0,
        tracking_main_leave: false,
        tracking_sub_leave: false,
        fonts: MenuFonts::new(),
        result: None,
        done: false,
    };

    MENU_SESSION.with(|c| *c.borrow_mut() = Some(session));
    paint_main_menu();

    unsafe {
        let _ = SetWindowPos(main_hwnd, HWND_TOPMOST, main_x, main_y, 0, 0, SWP_NOSIZE);
        let _ = ShowWindow(main_hwnd, SW_SHOW);
        let _ = SetForegroundWindow(main_hwnd);
    }

    let mut msg = MSG::default();
    loop {
        let is_done = MENU_SESSION.with(|c| c.borrow().as_ref().is_none_or(|s| s.done));
        if is_done {
            break;
        }
        let status = unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) };
        if status.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    MENU_SESSION.with(|c| {
        let taken = c.borrow_mut().take();
        if let Some(s) = taken {
            unsafe {
                if !s.sub_hwnd.is_invalid() {
                    let _ = DestroyWindow(s.sub_hwnd);
                }
                if !s.main_hwnd.is_invalid() {
                    let _ = DestroyWindow(s.main_hwnd);
                }
            }
            s.result
        } else {
            None
        }
    })
}

fn ensure_menu_window_classes() -> bool {
    MENU_CLASS_REGISTERED.with(|flag| {
        if *flag.borrow() {
            return true;
        }
        unsafe {
            let Ok(hmod) = GetModuleHandleW(None) else {
                return false;
            };
            let hinst = HINSTANCE::from(hmod);
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let wc_main = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(main_menu_wnd_proc),
                hInstance: hinst,
                hCursor: cursor,
                lpszClassName: w!("VellumTrayMenuMain"),
                ..Default::default()
            };
            let wc_sub = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(sub_menu_wnd_proc),
                hInstance: hinst,
                hCursor: cursor,
                lpszClassName: w!("VellumTrayMenuSub"),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc_main);
            let _ = RegisterClassExW(&wc_sub);
            *flag.borrow_mut() = true;
            true
        }
    })
}

fn monitor_work_and_dpi(pt: POINT) -> (i32, i32, i32, i32, f32) {
    unsafe {
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (l, t, r, b) = if GetMonitorInfoW(hmon, &mut info).as_bool() {
            (
                info.rcWork.left,
                info.rcWork.top,
                info.rcWork.right,
                info.rcWork.bottom,
            )
        } else {
            (0, 0, 1920, 1040)
        };
        let mut dpi_x = 96_u32;
        let mut dpi_y = 96_u32;
        let scale = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
            && dpi_x >= 72
        {
            (dpi_x as f32 / 96.0).clamp(1.0, 3.0)
        } else {
            1.0
        };
        (l, t, r, b, scale)
    }
}

fn lparam_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

fn wheel_delta(wparam: WPARAM) -> f32 {
    (((wparam.0 >> 16) & 0xFFFF) as i16 as f32) / 120.0
}

fn show_submenu() {
    let info = MENU_SESSION.with(|c| {
        let mut b = c.borrow_mut();
        let s = b.as_mut()?;
        if s.sub_hwnd.is_invalid() {
            return None;
        }
        s.sub_visible = true;
        Some((s.sub_hwnd, s.sub_x, s.sub_y))
    });
    if let Some((hwnd, x, y)) = info {
        paint_sub_menu();
        unsafe {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

fn hide_submenu() {
    let hwnd = MENU_SESSION.with(|c| {
        let mut b = c.borrow_mut();
        let s = b.as_mut()?;
        s.sub_visible = false;
        s.hovered_sub = None;
        Some(s.sub_hwnd)
    });
    if let Some(h) = hwnd {
        if !h.is_invalid() {
            unsafe {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

fn activate_main_item(item: MainItem) {
    if item == MainItem::ActivePlaylist {
        show_submenu();
        return;
    }
    let action = match item {
        MainItem::Open => TrayMenuAction::OpenSettings,
        MainItem::Next => TrayMenuAction::NextWallpaper,
        MainItem::Prev => TrayMenuAction::PrevWallpaper,
        MainItem::Random => TrayMenuAction::RandomWallpaper,
        MainItem::Pause => TrayMenuAction::TogglePause,
        MainItem::Mute => TrayMenuAction::ToggleMute,
        MainItem::FavoritesOnly => TrayMenuAction::ToggleFavoritesOnly,
        MainItem::Quit => TrayMenuAction::Quit,
        MainItem::ActivePlaylist => return,
    };
    MENU_SESSION.with(|c| {
        if let Some(s) = c.borrow_mut().as_mut() {
            s.result = Some(action);
            s.done = true;
        }
    });
}

fn activate_sub_item(idx: usize) {
    MENU_SESSION.with(|c| {
        if let Some(s) = c.borrow_mut().as_mut() {
            let chosen = if idx == 0 {
                None
            } else {
                s.state.playlists.get(idx - 1).map(|p| p.id.clone())
            };
            s.result = Some(TrayMenuAction::SetActivePlaylist(chosen));
            s.done = true;
        }
    });
}

unsafe extern "system" fn main_menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_ACTIVATE => {
            let code = (wparam.0 & 0xFFFF) as u32;
            if code == WA_INACTIVE {
                let other = HWND(lparam.0 as *mut c_void);
                MENU_SESSION.with(|c| {
                    if let Some(s) = c.borrow_mut().as_mut() {
                        if other != s.sub_hwnd {
                            s.done = true;
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let has_hover = MENU_SESSION.with(|c| {
                c.borrow()
                    .as_ref()
                    .is_some_and(|s| s.hovered_main.is_some())
            });
            unsafe {
                let id = if has_hover { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, id) {
                    SetCursor(cur);
                }
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let (mx, my) = lparam_xy(lparam);
            let mut need_paint = false;
            let mut open_sub = false;
            let mut close_sub = false;
            let mut need_track = false;

            MENU_SESSION.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    if !s.tracking_main_leave {
                        s.tracking_main_leave = true;
                        need_track = true;
                    }
                    let lx = mx / s.dpi_scale - SHADOW_PAD;
                    let ly = my / s.dpi_scale - SHADOW_PAD;
                    let hit = s.main_layout.hit_test(lx, ly);
                    if hit != s.hovered_main {
                        s.hovered_main = hit;
                        need_paint = true;
                    }
                    if hit == Some(MainItem::ActivePlaylist) {
                        if !s.sub_visible {
                            open_sub = true;
                        }
                    } else if hit.is_some() && s.sub_visible {
                        close_sub = true;
                    }
                }
            });

            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            if open_sub {
                show_submenu();
            } else if close_sub {
                hide_submenu();
            }
            if need_paint {
                paint_main_menu();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let need_paint = MENU_SESSION.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    s.tracking_main_leave = false;
                    if !s.sub_visible && s.hovered_main.take().is_some() {
                        return true;
                    }
                }
                false
            });
            if need_paint {
                paint_main_menu();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (mx, my) = lparam_xy(lparam);
            let hit = MENU_SESSION.with(|c| {
                c.borrow().as_ref().and_then(|s| {
                    let lx = mx / s.dpi_scale - SHADOW_PAD;
                    let ly = my / s.dpi_scale - SHADOW_PAD;
                    s.main_layout.hit_test(lx, ly)
                })
            });
            if let Some(item) = hit {
                activate_main_item(item);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                MENU_SESSION.with(|c| {
                    if let Some(s) = c.borrow_mut().as_mut() {
                        s.done = true;
                    }
                });
            } else if vk == VK_DOWN.0 || vk == VK_UP.0 {
                let step: isize = if vk == VK_DOWN.0 { 1 } else { -1 };
                MENU_SESSION.with(|c| {
                    if let Some(s) = c.borrow_mut().as_mut() {
                        if s.sub_visible {
                            let count = 1 + s.state.playlists.len();
                            let next = match s.hovered_sub {
                                Some(i) => (i as isize + step).rem_euclid(count as isize) as usize,
                                None => 0,
                            };
                            s.hovered_sub = Some(next);
                        } else {
                            let n = MainItem::ALL.len() as isize;
                            let next = match s.hovered_main {
                                Some(m) => (m.index() as isize + step).rem_euclid(n) as usize,
                                None => 0,
                            };
                            s.hovered_main = MainItem::from_index(next);
                        }
                    }
                });
                paint_main_menu();
                paint_sub_menu();
            } else if vk == VK_RIGHT.0 || vk == VK_LEFT.0 {
                let action = MENU_SESSION.with(|c| {
                    c.borrow().as_ref().map(|s| {
                        let is_pl = s.hovered_main == Some(MainItem::ActivePlaylist);
                        let sub_on_left = s.sub_x < s.main_x;
                        let closing_dir =
                            (sub_on_left && vk == VK_RIGHT.0) || (!sub_on_left && vk == VK_LEFT.0);
                        (s.sub_visible, is_pl, closing_dir)
                    })
                });
                if let Some((sub_vis, is_pl, closing_dir)) = action {
                    if sub_vis && closing_dir {
                        hide_submenu();
                    } else if is_pl {
                        show_submenu();
                    } else {
                        hide_submenu();
                    }
                }
            } else if vk == VK_RETURN.0 {
                let target = MENU_SESSION.with(|c| {
                    c.borrow()
                        .as_ref()
                        .map(|s| (s.sub_visible, s.hovered_sub, s.hovered_main))
                });
                if let Some((sub_vis, sub_idx, main_item)) = target {
                    if sub_vis {
                        if let Some(i) = sub_idx {
                            activate_sub_item(i);
                        }
                    } else if let Some(item) = main_item {
                        activate_main_item(item);
                    }
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn sub_menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let has_hover = MENU_SESSION.with(|c| {
                c.borrow()
                    .as_ref()
                    .is_some_and(|s| s.hovered_sub.is_some())
            });
            unsafe {
                let id = if has_hover { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, id) {
                    SetCursor(cur);
                }
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let (mx, my) = lparam_xy(lparam);
            let mut need_paint = false;
            let mut need_track = false;
            MENU_SESSION.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    if !s.tracking_sub_leave {
                        s.tracking_sub_leave = true;
                        need_track = true;
                    }
                    let lx = mx / s.dpi_scale - SHADOW_PAD;
                    let ly = my / s.dpi_scale - SHADOW_PAD;
                    let hit = s
                        .sub_layout
                        .hit_test(lx, ly, s.sub_scroll_y, 1 + s.state.playlists.len());
                    if hit != s.hovered_sub {
                        s.hovered_sub = hit;
                        need_paint = true;
                    }
                }
            });
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            if need_paint {
                paint_sub_menu();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let need_paint = MENU_SESSION.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    s.tracking_sub_leave = false;
                    if s.hovered_sub.take().is_some() {
                        return true;
                    }
                }
                false
            });
            if need_paint {
                paint_sub_menu();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = wheel_delta(wparam);
            let need_paint = MENU_SESSION.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    let next = (s.sub_scroll_y - delta * SUB_ROW_H * 2.0)
                        .clamp(0.0, s.sub_layout.max_scroll);
                    if (next - s.sub_scroll_y).abs() > 0.1 {
                        s.sub_scroll_y = next;
                        return true;
                    }
                }
                false
            });
            if need_paint {
                paint_sub_menu();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (mx, my) = lparam_xy(lparam);
            let hit = MENU_SESSION.with(|c| {
                c.borrow().as_ref().and_then(|s| {
                    let lx = mx / s.dpi_scale - SHADOW_PAD;
                    let ly = my / s.dpi_scale - SHADOW_PAD;
                    s.sub_layout
                        .hit_test(lx, ly, s.sub_scroll_y, 1 + s.state.playlists.len())
                })
            });
            if let Some(idx) = hit {
                activate_sub_item(idx);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

// ---------------------------------------------------------------------------
// Vector Rendering (tiny-skia + ab_glyph) -> Win32 UpdateLayeredWindow
// ---------------------------------------------------------------------------

fn paint_main_menu() {
    MENU_SESSION.with(|c| {
        let borrow = c.borrow();
        let Some(s) = borrow.as_ref() else { return };
        if let Some(pm) = render_main_pixmap(
            &s.state,
            &s.main_layout,
            s.hovered_main,
            s.dpi_scale,
            &s.fonts,
        ) {
            present_layered(s.main_hwnd, s.main_x, s.main_y, &pm);
        }
    });
}

fn paint_sub_menu() {
    MENU_SESSION.with(|c| {
        let borrow = c.borrow();
        let Some(s) = borrow.as_ref() else { return };
        if !s.sub_visible || s.sub_hwnd.is_invalid() {
            return;
        }
        if let Some(pm) = render_sub_pixmap(
            &s.state,
            &s.sub_layout,
            s.hovered_sub,
            s.sub_scroll_y,
            s.dpi_scale,
            &s.fonts,
        ) {
            present_layered(s.sub_hwnd, s.sub_x, s.sub_y, &pm);
        }
    });
}

fn render_main_pixmap(
    state: &TrayMenuState,
    layout: &MainLayout,
    hovered: Option<MainItem>,
    scale: f32,
    fonts: &MenuFonts,
) -> Option<Pixmap> {
    let s = Strings::new(state.language);
    let win_w = ((layout.card_w + SHADOW_PAD * 2.0) * scale).round() as u32;
    let win_h = ((layout.card_h + SHADOW_PAD * 2.0) * scale).round() as u32;
    let mut pm = Pixmap::new(win_w, win_h)?;

    draw_card_shell(&mut pm, layout.card_w, layout.card_h, scale);

    let ox = SHADOW_PAD;
    let oy = SHADOW_PAD;

    // Header: Monochrome V badge + "Vellum" + LIVE/PAUSED pill + active wallpaper subtitle
    draw_brand_badge(&mut pm, ox + 14.0, oy + 12.0, 28.0, scale);
    draw_text(
        &mut pm,
        &fonts.semibold,
        "Vellum",
        13.5,
        ox + 50.0,
        oy + 12.0,
        scale,
        COL_TEXT_PRIMARY,
    );

    let sub_name = truncate_text(&state.active_wallpaper_name, 22);
    draw_text(
        &mut pm,
        &fonts.medium,
        &sub_name,
        11.0,
        ox + 50.0,
        oy + 30.0,
        scale,
        COL_TEXT_SECONDARY,
    );

    // Status pill top-right
    let (status_txt, status_col) = if state.paused {
        ("PAUSED", COL_STATUS_PAUSED)
    } else {
        ("LIVE", COL_STATUS_LIVE)
    };
    let pill_w = if state.paused { 56.0 } else { 46.0 };
    let pill_x = ox + layout.card_w - 14.0 - pill_w;
    let pill_y = oy + 13.0;
    fill_round_rect(&mut pm, pill_x, pill_y, pill_w, 18.0, 9.0, scale, COL_BADGE_BG);
    fill_circle(&mut pm, pill_x + 9.0, pill_y + 9.0, 3.0, scale, status_col);
    draw_text(
        &mut pm,
        &fonts.mono,
        status_txt,
        9.5,
        pill_x + 15.5,
        pill_y + 4.5,
        scale,
        COL_TEXT_PRIMARY,
    );

    // Dividers
    for dy in layout.dividers_y {
        fill_rect(
            &mut pm,
            ox + 12.0,
            oy + dy,
            layout.card_w - 24.0,
            1.0,
            scale,
            COL_DIVIDER,
        );
    }

    // Active playlist display label
    let active_pl_name = state
        .active_playlist_id
        .as_ref()
        .and_then(|id| state.playlists.iter().find(|p| &p.id == id))
        .map(|p| p.name.as_str())
        .unwrap_or_else(|| s.all_wallpapers());
    let pl_badge = truncate_text(active_pl_name, 11);

    // Action rows
    for (item, ry) in layout.rows {
        let is_hov = hovered == Some(item);
        let is_quit = item == MainItem::Quit;

        if is_hov {
            let bg = if is_quit {
                COL_EXIT_HOVER_BG
            } else {
                COL_ROW_HOVER
            };
            fill_round_rect(
                &mut pm,
                ox + CARD_PAD_X,
                oy + ry + 1.0,
                layout.card_w - CARD_PAD_X * 2.0,
                ROW_H - 2.0,
                ROW_RADIUS,
                scale,
                bg,
            );
        }

        let fg = if is_quit && is_hov {
            COL_EXIT_HOVER_FG
        } else {
            COL_TEXT_PRIMARY
        };
        let ic_col = if is_quit && is_hov {
            COL_EXIT_HOVER_FG
        } else if is_hov {
            COL_TEXT_PRIMARY
        } else {
            COL_ICON_DEFAULT
        };

        let label = match item {
            MainItem::Open => s.tray_open(),
            MainItem::Next => s.tray_next(),
            MainItem::Prev => s.tray_prev(),
            MainItem::Random => s.tray_random(),
            MainItem::ActivePlaylist => s.tray_playlists(),
            MainItem::Pause => s.tray_pause(),
            MainItem::Mute => s.tray_mute(),
            MainItem::FavoritesOnly => s.tray_favorites_only(),
            MainItem::Quit => s.tray_quit(),
        };

        let cy = oy + ry + ROW_H * 0.5;
        draw_row_icon(&mut pm, item, ox + 22.0, cy, scale, ic_col);
        draw_text(
            &mut pm,
            &fonts.medium,
            label,
            12.5,
            ox + 39.0,
            oy + ry + 10.0,
            scale,
            fg,
        );

        // Right accessories
        match item {
            MainItem::Open => {
                let sc = truncate_text(&state.open_shortcut, 12);
                let tw = measure_text(&fonts.mono, &sc, 10.0);
                draw_text(
                    &mut pm,
                    &fonts.mono,
                    &sc,
                    10.0,
                    ox + layout.card_w - 14.0 - tw,
                    oy + ry + 11.5,
                    scale,
                    COL_TEXT_MUTED,
                );
            }
            MainItem::ActivePlaylist => {
                // Badge + right chevron
                let bw = measure_text(&fonts.medium, &pl_badge, 10.5) + 12.0;
                let bx = ox + layout.card_w - 28.0 - bw;
                fill_round_rect(
                    &mut pm,
                    bx,
                    oy + ry + 8.0,
                    bw,
                    18.0,
                    5.0,
                    scale,
                    COL_BADGE_BG,
                );
                draw_text(
                    &mut pm,
                    &fonts.medium,
                    &pl_badge,
                    10.5,
                    bx + 6.0,
                    oy + ry + 11.5,
                    scale,
                    COL_TEXT_SECONDARY,
                );
                draw_chevron_right(&mut pm, ox + layout.card_w - 17.0, cy, scale, COL_TEXT_MUTED);
            }
            MainItem::Pause => {
                draw_pill_toggle(
                    &mut pm,
                    ox + layout.card_w - 14.0 - 32.0,
                    cy - 9.0,
                    state.paused,
                    scale,
                );
            }
            MainItem::Mute => {
                draw_pill_toggle(
                    &mut pm,
                    ox + layout.card_w - 14.0 - 32.0,
                    cy - 9.0,
                    state.muted,
                    scale,
                );
            }
            MainItem::FavoritesOnly => {
                draw_pill_toggle(
                    &mut pm,
                    ox + layout.card_w - 14.0 - 32.0,
                    cy - 9.0,
                    state.favorites_only,
                    scale,
                );
            }
            _ => {}
        }
    }

    Some(pm)
}

fn render_sub_pixmap(
    state: &TrayMenuState,
    layout: &SubLayout,
    hovered: Option<usize>,
    scroll_y: f32,
    scale: f32,
    fonts: &MenuFonts,
) -> Option<Pixmap> {
    let s = Strings::new(state.language);
    let win_w = ((layout.card_w + SHADOW_PAD * 2.0) * scale).round() as u32;
    let win_h = ((layout.card_h + SHADOW_PAD * 2.0) * scale).round() as u32;
    let mut pm = Pixmap::new(win_w, win_h)?;

    draw_card_shell(&mut pm, layout.card_w, layout.card_h, scale);

    let ox = SHADOW_PAD;
    let oy = SHADOW_PAD;

    draw_text(
        &mut pm,
        &fonts.mono,
        &s.tray_playlists().to_ascii_uppercase(),
        10.0,
        ox + 14.0,
        oy + 11.0,
        scale,
        COL_TEXT_MUTED,
    );
    fill_rect(
        &mut pm,
        ox + 12.0,
        oy + SUB_HEADER_H,
        layout.card_w - 24.0,
        1.0,
        scale,
        COL_DIVIDER,
    );

    let total_entries = 1 + state.playlists.len();
    for idx in 0..total_entries {
        let ry = layout.list_top + (idx as f32) * SUB_ROW_H - scroll_y;
        if ry + SUB_ROW_H <= layout.list_top || ry >= layout.list_top + layout.list_h {
            continue;
        }
        let is_hov = hovered == Some(idx);
        let (name, count, is_active) = if idx == 0 {
            (
                s.all_wallpapers(),
                state.total_wallpapers,
                state.active_playlist_id.is_none(),
            )
        } else {
            let pl = &state.playlists[idx - 1];
            (
                pl.name.as_str(),
                pl.items.len(),
                state.active_playlist_id.as_deref() == Some(pl.id.as_str()),
            )
        };

        if is_hov {
            fill_round_rect(
                &mut pm,
                ox + CARD_PAD_X,
                oy + ry + 1.0,
                layout.card_w - CARD_PAD_X * 2.0,
                SUB_ROW_H - 2.0,
                ROW_RADIUS,
                scale,
                COL_ROW_HOVER,
            );
        }

        let cy = oy + ry + SUB_ROW_H * 0.5;
        if is_active {
            fill_circle(&mut pm, ox + 19.0, cy, 3.5, scale, COL_STATUS_LIVE);
        } else {
            fill_circle(&mut pm, ox + 19.0, cy, 2.0, scale, COL_TEXT_MUTED);
        }

        let label = truncate_text(name, 20);
        draw_text(
            &mut pm,
            if is_active {
                &fonts.semibold
            } else {
                &fonts.medium
            },
            &label,
            12.0,
            ox + 32.0,
            oy + ry + 9.5,
            scale,
            if is_active || is_hov {
                COL_TEXT_PRIMARY
            } else {
                COL_TEXT_SECONDARY
            },
        );

        let cnt_str = format!("{count}");
        let cw = measure_text(&fonts.mono, &cnt_str, 10.5);
        draw_text(
            &mut pm,
            &fonts.mono,
            &cnt_str,
            10.5,
            ox + layout.card_w - 14.0 - cw,
            oy + ry + 10.5,
            scale,
            COL_TEXT_MUTED,
        );
    }

    // Subtle scrollbar when scrollable
    if layout.max_scroll > 0.5 {
        let track_x = ox + layout.card_w - 5.0;
        fill_round_rect(
            &mut pm,
            track_x,
            oy + layout.list_top + 2.0,
            3.0,
            layout.list_h - 4.0,
            1.5,
            scale,
            COL_SCROLL_TRACK,
        );
        let ratio = layout.list_h / (layout.list_h + layout.max_scroll);
        let thumb_h = ((layout.list_h - 4.0) * ratio).max(20.0);
        let travel = (layout.list_h - 4.0) - thumb_h;
        let thumb_y = oy + layout.list_top + 2.0 + travel * (scroll_y / layout.max_scroll);
        fill_round_rect(
            &mut pm,
            track_x,
            thumb_y,
            3.0,
            thumb_h,
            1.5,
            scale,
            COL_SCROLL_THUMB,
        );
    }

    Some(pm)
}

fn draw_card_shell(pm: &mut Pixmap, card_w: f32, card_h: f32, scale: f32) {
    // Soft multi-pass ambient drop shadow
    for i in (1..=6).rev() {
        let spread = (i as f32) * 1.9;
        let y_off = (i as f32) * 0.9;
        let alpha = (20u8).saturating_sub((i as u8) * 2);
        fill_round_rect(
            pm,
            SHADOW_PAD - spread,
            SHADOW_PAD - spread * 0.4 + y_off,
            card_w + spread * 2.0,
            card_h + spread * 1.5,
            CARD_RADIUS + spread * 0.5,
            scale,
            [0, 0, 0, alpha],
        );
    }

    // Floating monochrome card fill + 1px border + subtle top sheen
    fill_round_rect(pm, SHADOW_PAD, SHADOW_PAD, card_w, card_h, CARD_RADIUS, scale, COL_CARD_BG);
    stroke_round_rect(
        pm,
        SHADOW_PAD + 0.5,
        SHADOW_PAD + 0.5,
        card_w - 1.0,
        card_h - 1.0,
        CARD_RADIUS - 0.5,
        1.0,
        scale,
        COL_CARD_BORDER,
    );
    fill_rect(
        pm,
        SHADOW_PAD + CARD_RADIUS,
        SHADOW_PAD + 1.0,
        card_w - CARD_RADIUS * 2.0,
        1.0,
        scale,
        COL_CARD_SHEEN,
    );
}

fn draw_brand_badge(pm: &mut Pixmap, x: f32, y: f32, size: f32, scale: f32) {
    static BRAND_PIXMAP: OnceLock<Option<Pixmap>> = OnceLock::new();
    let icon = BRAND_PIXMAP.get_or_init(|| Pixmap::decode_png(VELLUM_ICON_PNG).ok());
    if let Some(src) = icon {
        let sx = (size * scale) / (src.width() as f32);
        let sy = (size * scale) / (src.height() as f32);
        let paint = PixmapPaint {
            opacity: 1.0,
            blend_mode: BlendMode::SourceOver,
            quality: FilterQuality::Bilinear,
        };
        let xform = Transform::from_scale(sx, sy).post_translate(x * scale, y * scale);
        pm.draw_pixmap(0, 0, src.as_ref(), &paint, xform, None);
    }
}

fn draw_pill_toggle(pm: &mut Pixmap, x: f32, y: f32, on: bool, scale: f32) {
    let w = 32.0;
    let h = 18.0;
    let bg = if on { COL_ACCENT_FILL } else { COL_TOGGLE_OFF_BG };
    let border = if on {
        COL_ACCENT_FILL
    } else {
        COL_TOGGLE_OFF_BORDER
    };
    fill_round_rect(pm, x, y, w, h, 9.0, scale, bg);
    stroke_round_rect(pm, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 8.5, 1.0, scale, border);
    let kx = if on { x + w - 9.0 } else { x + 9.0 };
    let kc = if on {
        COL_ACCENT_INK
    } else {
        COL_TOGGLE_OFF_KNOB
    };
    fill_circle(pm, kx, y + h * 0.5, 6.2, scale, kc);
}

fn draw_chevron_right(pm: &mut Pixmap, cx: f32, cy: f32, scale: f32, col: [u8; 4]) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx - 2.2, cy - 4.0);
    pb.line_to(cx + 2.2, cy);
    pb.line_to(cx - 2.2, cy + 4.0);
    if let Some(p) = pb.finish() {
        stroke_path(pm, &p, 1.4, scale, col);
    }
}

fn draw_row_icon(pm: &mut Pixmap, item: MainItem, cx: f32, cy: f32, scale: f32, col: [u8; 4]) {
    let mut pb = PathBuilder::new();
    match item {
        MainItem::Open => {
            stroke_round_rect(pm, cx - 5.5, cy - 5.0, 11.0, 10.0, 2.0, 1.35, scale, col);
            fill_rect(pm, cx - 5.0, cy - 2.2, 10.0, 1.2, scale, col);
            return;
        }
        MainItem::Next => {
            pb.move_to(cx - 4.5, cy - 4.2);
            pb.line_to(cx + 2.0, cy);
            pb.line_to(cx - 4.5, cy + 4.2);
            pb.close();
            if let Some(p) = pb.finish() {
                fill_path(pm, &p, scale, col);
            }
            fill_rect(pm, cx + 3.2, cy - 4.2, 1.6, 8.4, scale, col);
            return;
        }
        MainItem::Prev => {
            pb.move_to(cx + 4.5, cy - 4.2);
            pb.line_to(cx - 2.0, cy);
            pb.line_to(cx + 4.5, cy + 4.2);
            pb.close();
            if let Some(p) = pb.finish() {
                fill_path(pm, &p, scale, col);
            }
            fill_rect(pm, cx - 4.8, cy - 4.2, 1.6, 8.4, scale, col);
            return;
        }
        MainItem::Random => {
            pb.move_to(cx - 5.0, cy - 3.2);
            pb.line_to(cx + 4.8, cy + 3.2);
            pb.move_to(cx - 5.0, cy + 3.2);
            pb.line_to(cx + 4.8, cy - 3.2);
        }
        MainItem::ActivePlaylist => {
            pb.move_to(cx - 5.2, cy - 3.6);
            pb.line_to(cx + 5.2, cy - 3.6);
            pb.move_to(cx - 5.2, cy);
            pb.line_to(cx + 3.8, cy);
            pb.move_to(cx - 5.2, cy + 3.6);
            pb.line_to(cx + 2.0, cy + 3.6);
        }
        MainItem::Pause => {
            fill_round_rect(pm, cx - 4.0, cy - 4.5, 2.6, 9.0, 1.0, scale, col);
            fill_round_rect(pm, cx + 1.4, cy - 4.5, 2.6, 9.0, 1.0, scale, col);
            return;
        }
        MainItem::Mute => {
            pb.move_to(cx - 5.0, cy - 2.0);
            pb.line_to(cx - 2.0, cy - 2.0);
            pb.line_to(cx + 1.2, cy - 4.8);
            pb.line_to(cx + 1.2, cy + 4.8);
            pb.line_to(cx - 2.0, cy + 2.0);
            pb.line_to(cx - 5.0, cy + 2.0);
            pb.close();
            pb.move_to(cx + 3.2, cy - 2.4);
            pb.line_to(cx + 6.2, cy + 2.4);
            pb.move_to(cx + 6.2, cy - 2.4);
            pb.line_to(cx + 3.2, cy + 2.4);
        }
        MainItem::FavoritesOnly => {
            for i in 0..10 {
                let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 5.6 } else { 2.5 };
                let px = cx + r * ang.cos();
                let py = cy + r * ang.sin();
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            pb.close();
        }
        MainItem::Quit => {
            // Power glyph (arc + vertical stem)
            pb.move_to(cx, cy - 5.5);
            pb.line_to(cx, cy - 0.2);
            let steps = 16;
            for i in 0..=steps {
                let t = (i as f32) / (steps as f32);
                let ang = 0.55 + t * (std::f32::consts::TAU - 1.1);
                let px = cx + 4.8 * ang.sin();
                let py = cy - 4.8 * ang.cos();
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
        }
    }
    if let Some(p) = pb.finish() {
        stroke_path(pm, &p, 1.4, scale, col);
    }
}

// ---------------------------------------------------------------------------
// Low-level tiny-skia + ab_glyph helpers
// ---------------------------------------------------------------------------

fn rgba_paint(c: [u8; 4]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
    p.anti_alias = true;
    p
}

fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, scale: f32, col: [u8; 4]) {
    if let Some(r) = Rect::from_xywh(x * scale, y * scale, w * scale, h * scale) {
        pm.fill_rect(r, &rgba_paint(col), Transform::identity(), None);
    }
}

fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

#[allow(clippy::too_many_arguments)]
fn fill_round_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    scale: f32,
    col: [u8; 4],
) {
    if let Some(path) = round_rect_path(x * scale, y * scale, w * scale, h * scale, r * scale) {
        pm.fill_path(&path, &rgba_paint(col), FillRule::Winding, Transform::identity(), None);
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_round_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    scale: f32,
    col: [u8; 4],
) {
    if let Some(path) = round_rect_path(x * scale, y * scale, w * scale, h * scale, r * scale) {
        let st = Stroke {
            width: width * scale,
            ..Default::default()
        };
        pm.stroke_path(&path, &rgba_paint(col), &st, Transform::identity(), None);
    }
}

fn fill_circle(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, scale: f32, col: [u8; 4]) {
    if let Some(path) = PathBuilder::from_circle(cx * scale, cy * scale, r * scale) {
        pm.fill_path(&path, &rgba_paint(col), FillRule::Winding, Transform::identity(), None);
    }
}

fn fill_path(pm: &mut Pixmap, path: &Path, scale: f32, col: [u8; 4]) {
    pm.fill_path(
        path,
        &rgba_paint(col),
        FillRule::Winding,
        Transform::from_scale(scale, scale),
        None,
    );
}

fn stroke_path(pm: &mut Pixmap, path: &Path, width: f32, scale: f32, col: [u8; 4]) {
    let st = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    pm.stroke_path(
        path,
        &rgba_paint(col),
        &st,
        Transform::from_scale(scale, scale),
        None,
    );
}

fn measure_text(font: &FontRef<'static>, text: &str, size_pt: f32) -> f32 {
    let sf = font.as_scaled(PxScale::from(size_pt));
    let mut w = 0.0_f32;
    let mut prev = None;
    for ch in text.chars() {
        let gid = sf.glyph_id(ch);
        if let Some(p) = prev {
            w += sf.kern(p, gid);
        }
        w += sf.h_advance(gid);
        prev = Some(gid);
    }
    w
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    pm: &mut Pixmap,
    font: &FontRef<'static>,
    text: &str,
    size_pt: f32,
    x: f32,
    y: f32,
    scale: f32,
    col: [u8; 4],
) {
    let px_scale = PxScale::from(size_pt * scale);
    let sf = font.as_scaled(px_scale);
    let baseline = y * scale + sf.ascent();
    let mut pen_x = x * scale;
    let mut prev = None;

    let pw = pm.width() as i32;
    let ph = pm.height() as i32;
    let data = pm.data_mut();
    let sr = col[0] as f32;
    let sg = col[1] as f32;
    let sb = col[2] as f32;
    let sa = (col[3] as f32) / 255.0;

    for ch in text.chars() {
        let gid = sf.glyph_id(ch);
        if let Some(p) = prev {
            pen_x += sf.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(px_scale, ab_glyph::point(pen_x, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let bx = bounds.min.x.floor() as i32;
            let by = bounds.min.y.floor() as i32;
            outlined.draw(|gx, gy, cov| {
                let px = bx + gx as i32;
                let py = by + gy as i32;
                if px < 0 || py < 0 || px >= pw || py >= ph {
                    return;
                }
                let a = (cov * sa).clamp(0.0, 1.0);
                if a <= 0.002 {
                    return;
                }
                let idx = ((py * pw + px) * 4) as usize;
                let inv = 1.0 - a;
                // Premultiplied RGBA source-over blend
                data[idx] = (sr * a + (data[idx] as f32) * inv).min(255.0) as u8;
                data[idx + 1] = (sg * a + (data[idx + 1] as f32) * inv).min(255.0) as u8;
                data[idx + 2] = (sb * a + (data[idx + 2] as f32) * inv).min(255.0) as u8;
                data[idx + 3] = (255.0 * a + (data[idx + 3] as f32) * inv).min(255.0) as u8;
            });
        }
        pen_x += sf.h_advance(gid);
        prev = Some(gid);
    }
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        format!(
            "{}...",
            s.chars().take(max_chars.saturating_sub(2)).collect::<String>()
        )
    }
}

/// Upload premultiplied RGBA `Pixmap` into a Win32 `WS_EX_LAYERED` window via `UpdateLayeredWindow`.
fn present_layered(hwnd: HWND, x: i32, y: i32, pm: &Pixmap) {
    let w = pm.width() as i32;
    let h = pm.height() as i32;
    if w <= 0 || h <= 0 {
        return;
    }

    unsafe {
        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = ptr::null_mut();
        let hbm: HBITMAP = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            Ok(b) => b,
            Err(_) => {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(HWND::default(), screen_dc);
                return;
            }
        };

        if !bits.is_null() {
            let src = pm.data();
            let dst = std::slice::from_raw_parts_mut(bits as *mut u8, src.len());
            // Convert premultiplied RGBA -> premultiplied BGRA for Win32 ULW_ALPHA
            for (d, s) in dst
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0.iter())
            {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
        }

        let old: HGDIOBJ = SelectObject(mem_dc, HGDIOBJ(hbm.0));
        let dst_pt = POINT { x, y };
        let src_pt = POINT { x: 0, y: 0 };
        let size = SIZE { cx: w, cy: h };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };

        let _ = UpdateLayeredWindow(
            hwnd,
            screen_dc,
            Some(&dst_pt),
            Some(&size),
            mem_dc,
            Some(&src_pt),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );

        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn custom_tray_menu_renders_clean_pixmap() {
        let state = TrayMenuState {
            language: Language::English,
            active_wallpaper_name: "MAikawa09.webm".to_string(),
            total_wallpapers: 12,
            paused: false,
            muted: true,
            favorites_only: false,
            open_shortcut: "Ctrl+Alt+W".to_string(),
            playlists: vec![Playlist {
                id: "current".to_string(),
                name: "Current".to_string(),
                items: vec![PathBuf::from("MAikawa09.webm")],
            }],
            active_playlist_id: Some("current".to_string()),
        };
        let layout = MainLayout::compute();
        let fonts = MenuFonts::new();
        let pm = render_main_pixmap(&state, &layout, Some(MainItem::ActivePlaylist), 1.5, &fonts)
            .expect("render main tray pixmap");
        assert!(pm.width() > 200 && pm.height() > 200);

        let sub_layout = SubLayout::compute(1 + state.playlists.len());
        let sub_pm = render_sub_pixmap(&state, &sub_layout, Some(1), 0.0, 1.5, &fonts)
            .expect("render sub tray pixmap");
        assert!(sub_pm.width() > 200 && sub_pm.height() > 80);

        let scratch = std::path::Path::new(
            r"C:\Users\MUK\.gemini\antigravity\brain\211aa29f-0a6d-433a-9bf7-6883170f08d5\scratch",
        );
        if scratch.exists() {
            let _ = pm.save_png(scratch.join("tray_menu_main.png"));
            let _ = sub_pm.save_png(scratch.join("tray_menu_sub.png"));
        }
    }
}
