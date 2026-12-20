pub mod tray;
#[cfg(target_os = "windows")]
pub mod tray_menu;

use crate::config::{Config, MultiMonitorMode, TransitionDirection, TransitionType};
use crate::hotkey_spec::{self, HotkeyAction};
use crate::ipc::{self, DaemonStatus, IncomingIpc, IpcCommand, IpcResponse, IpcServerGuard};
use crate::media::{self, PlaylistNavigator};
use crate::playback::audio::VideoAudioController;
use crate::playback::ffmpeg::is_ffmpeg_available;
use crate::playback::{self, ActiveMedia, DecodedFrame};
use crate::platform::{self, AutoPauseReason, DesktopAttachment, DesktopLayout};
use crate::renderer::{FrameUpload, Renderer};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray::TrayController;
use tray_icon::menu::{MenuEvent, MenuId};
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

#[derive(Debug)]
enum DaemonEvent {
    WakeFrame,
    IpcReady,
    TrayMenu(MenuId),
    TrayClick,
    #[cfg(target_os = "windows")]
    TrayRightClick,
    Hotkey(u32),
    FolderChanged,
}

struct PendingTransition {
    kind: TransitionType,
    direction: TransitionDirection,
    duration_ms: u32,
}

struct MediaSlot {
    media: ActiveMedia,
    pending_transition: Option<PendingTransition>,
}

struct HotkeyRegistry {
    manager: GlobalHotKeyManager,
    registered: Vec<HotKey>,
    id_to_action: HashMap<u32, HotkeyAction>,
    id_to_wallpaper: HashMap<u32, PathBuf>,
    warnings: Vec<(HotkeyAction, String)>,
    wallpaper_warnings: Vec<(PathBuf, String)>,
}

impl HotkeyRegistry {
    fn new() -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new()
            .map_err(|e| format!("Failed to initialize global hotkey manager: {e}"))?;
        Ok(Self {
            manager,
            registered: Vec::new(),
            id_to_action: HashMap::new(),
            id_to_wallpaper: HashMap::new(),
            warnings: Vec::new(),
            wallpaper_warnings: Vec::new(),
        })
    }

    fn reload(&mut self, cfg: &Config) {
        if !self.registered.is_empty() {
            let _ = self.manager.unregister_all(&self.registered);
            self.registered.clear();
            self.id_to_action.clear();
            self.id_to_wallpaper.clear();
        }
        self.warnings = hotkey_spec::find_internal_conflicts(&cfg.shortcuts);
        self.wallpaper_warnings = hotkey_spec::find_wallpaper_shortcut_conflicts(
            &cfg.shortcuts,
            &cfg.library.wallpaper_shortcuts,
        );

        for action in HotkeyAction::ALL {
            let spec = action.get(&cfg.shortcuts);
            if spec.trim().is_empty() {
                continue;
            }
            match hotkey_spec::parse_hotkey(spec) {
                Ok(hk) => {
                    if self.id_to_action.contains_key(&hk.id()) {
                        continue;
                    }
                    match self.manager.register(hk) {
                        Ok(()) => {
                            self.id_to_action.insert(hk.id(), action);
                            self.registered.push(hk);
                        }
                        Err(err) => {
                            let msg = format!(
                                "Shortcut '{spec}' could not be registered (likely in use by another app): {err}"
                            );
                            log::warn!("{msg}");
                            self.warnings.push((action, msg));
                        }
                    }
                }
                Err(err) => {
                    log::warn!("Invalid hotkey '{spec}': {err}");
                }
            }
        }

        // Register custom per-wallpaper shortcuts
        for ws in &cfg.library.wallpaper_shortcuts {
            let spec = ws.shortcut.trim();
            if spec.is_empty() || !ws.path.exists() {
                continue;
            }
            if let Ok(hk) = hotkey_spec::parse_hotkey(spec) {
                if self.id_to_action.contains_key(&hk.id())
                    || self.id_to_wallpaper.contains_key(&hk.id())
                {
                    continue;
                }
                match self.manager.register(hk) {
                    Ok(()) => {
                        self.id_to_wallpaper.insert(hk.id(), ws.path.clone());
                        self.registered.push(hk);
                    }
                    Err(err) => {
                        let msg = format!(
                            "Shortcut '{spec}' could not be registered (likely in use by another app): {err}"
                        );
                        log::warn!("{msg}");
                        self.wallpaper_warnings.push((ws.path.clone(), msg));
                    }
                }
            }
        }
    }
}

struct DaemonApp {
    proxy: EventLoopProxy<DaemonEvent>,
    config: Config,
    layout: DesktopLayout,
    attachment: DesktopAttachment,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    tray: Option<TrayController>,
    hotkeys: Option<HotkeyRegistry>,
    watcher: Option<RecommendedWatcher>,
    watched_paths: Vec<PathBuf>,
    ipc_rx: Receiver<IncomingIpc>,
    _ipc_guard: Option<IpcServerGuard>,
    slots: HashMap<String, MediaSlot>,
    navigator: PlaylistNavigator,
    audio: VideoAudioController,
    user_paused: bool,
    auto_pause_reason: Option<AutoPauseReason>,
    last_auto_change: Instant,
    last_layout_check: Instant,
    last_autopause_check: Instant,
    last_folder_sync: Instant,
    folder_sync_pending: bool,
    config_save_due: Option<Instant>,
    memory_trim_due: Option<Instant>,
    was_transitioning: bool,
    settings_child: Option<Child>,
    quit_requested: bool,
}

pub fn run_daemon() -> Result<(), String> {
    platform::init_dpi_awareness();

    let mut config = Config::load();
    let added = media::sync_watched_folders(&mut config);
    if added > 0 {
        let _ = config.save();
    }

    let event_loop = EventLoop::<DaemonEvent>::with_user_event()
        .build()
        .map_err(|e| format!("Failed to create event loop: {e}"))?;
    let proxy = event_loop.create_proxy();

    // Wire zero-latency event callbacks for Tray Menu, Tray Click, and Global Hotkeys.
    {
        let p = proxy.clone();
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            let _ = p.send_event(DaemonEvent::TrayMenu(ev.id));
        }));
    }
    {
        let p = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| match ev {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                let _ = p.send_event(DaemonEvent::TrayClick);
            }
            #[cfg(target_os = "windows")]
            TrayIconEvent::Click {
                button: MouseButton::Right,
                button_state: MouseButtonState::Up,
                ..
            } => {
                let _ = p.send_event(DaemonEvent::TrayRightClick);
            }
            _ => {}
        }));
    }
    {
        let p = proxy.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            if ev.state == HotKeyState::Pressed {
                let _ = p.send_event(DaemonEvent::Hotkey(ev.id));
            }
        }));
    }

    let (ipc_tx, ipc_rx) = mpsc::channel();
    let wake_ipc = {
        let p = proxy.clone();
        Box::new(move || {
            let _ = p.send_event(DaemonEvent::IpcReady);
        })
    };
    let ipc_guard = match ipc::start_ipc_server(ipc_tx, wake_ipc) {
        Ok(g) => Some(g),
        Err(e) => {
            log::error!("IPC server failed to start: {e}");
            None
        }
    };

    let layout = platform::detect_desktop_layout();
    let audio = VideoAudioController::new(config.video.muted, config.video.volume);

    let mut app = DaemonApp {
        proxy,
        config,
        layout,
        attachment: DesktopAttachment::default(),
        window: None,
        renderer: None,
        tray: None,
        hotkeys: None,
        watcher: None,
        watched_paths: Vec::new(),
        ipc_rx,
        _ipc_guard: ipc_guard,
        slots: HashMap::new(),
        navigator: PlaylistNavigator::default(),
        audio,
        user_paused: false,
        auto_pause_reason: None,
        last_auto_change: Instant::now(),
        last_layout_check: Instant::now(),
        last_autopause_check: Instant::now(),
        last_folder_sync: Instant::now(),
        folder_sync_pending: false,
        config_save_due: None,
        memory_trim_due: Some(Instant::now() + Duration::from_millis(900)),
        was_transitioning: false,
        settings_child: None,
        quit_requested: false,
    };

    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("Event loop error: {e}"))
}

impl DaemonApp {
    fn effectively_paused(&self) -> bool {
        self.user_paused || self.auto_pause_reason.is_some()
    }

    fn wake_callback(&self) -> Arc<dyn Fn() + Send + Sync> {
        let proxy = self.proxy.clone();
        Arc::new(move || {
            let _ = proxy.send_event(DaemonEvent::WakeFrame);
        })
    }

    fn init_runtime(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        self.layout = platform::detect_desktop_layout();

        let attrs = Window::default_attributes()
            .with_title("Vellum Wallpaper Surface")
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_inner_size(PhysicalSize::new(
                self.layout.virtual_width,
                self.layout.virtual_height,
            ))
            .with_position(PhysicalPosition::new(
                self.layout.virtual_x,
                self.layout.virtual_y,
            ));

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("Failed to create wallpaper window: {e}");
                event_loop.exit();
                return;
            }
        };

        match platform::attach_wallpaper_window(&window, &self.layout) {
            Ok(att) => self.attachment = att,
            Err(e) => log::error!("Failed to attach wallpaper window to desktop: {e}"),
        }

        match Renderer::new(
            Arc::clone(&window),
            self.layout.virtual_width,
            self.layout.virtual_height,
        ) {
            Ok(r) => self.renderer = Some(r),
            Err(e) => {
                log::error!("Failed to initialize GPU renderer: {e}");
                event_loop.exit();
                return;
            }
        }

        self.window = Some(window);

        // System tray
        match TrayController::new(
            self.config.general.language,
            self.user_paused,
            self.config.video.muted,
            self.config.display.favorites_only,
            &self.config.library.playlists,
            self.config.library.active_playlist_id.as_deref(),
        ) {
            Ok(t) => self.tray = Some(t),
            Err(e) => log::error!("Tray init error: {e}"),
        }

        // Global hotkeys
        match HotkeyRegistry::new() {
            Ok(mut reg) => {
                reg.reload(&self.config);
                self.hotkeys = Some(reg);
            }
            Err(e) => log::error!("Hotkey init error: {e}"),
        }

        // Folder watcher
        self.rebuild_folder_watcher();

        // Restore last active wallpaper(s)
        self.restore_configured_wallpapers(false);

        // Initial render
        self.render_if_needed();
    }

    fn rebuild_folder_watcher(&mut self) {
        if self.watched_paths == self.config.general.watched_folders && self.watcher.is_some() {
            return;
        }
        self.watcher = None;
        self.watched_paths = self.config.general.watched_folders.clone();
        if self.watched_paths.is_empty() {
            return;
        }

        let proxy = self.proxy.clone();
        let watcher_res = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res {
                if matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_)
                ) {
                    let _ = proxy.send_event(DaemonEvent::FolderChanged);
                }
            }
        });

        if let Ok(mut watcher) = watcher_res {
            for dir in &self.watched_paths {
                if dir.exists() {
                    if let Err(e) = watcher.watch(dir, RecursiveMode::Recursive) {
                        log::warn!("Failed watching folder {}: {e}", dir.display());
                    }
                }
            }
            self.watcher = Some(watcher);
        }
    }

    fn restore_configured_wallpapers(&mut self, animate: bool) {
        match self.config.display.multi_monitor_mode {
            MultiMonitorMode::Same | MultiMonitorMode::Span => {
                let target = self
                    .config
                    .library
                    .active_wallpaper
                    .clone()
                    .filter(|p| p.exists())
                    .or_else(|| media::effective_playlist(&self.config).into_iter().next());

                if let Some(path) = target {
                    self.config.library.active_wallpaper = Some(path.clone());
                    self.navigator.record_current(&path);
                    self.load_slot("__global__", &path, animate);
                }
            }
            MultiMonitorMode::PerMonitor => {
                let monitors = self.layout.monitors.clone();
                let fallback = self
                    .config
                    .library
                    .active_wallpaper
                    .clone()
                    .filter(|p| p.exists())
                    .or_else(|| media::effective_playlist(&self.config).into_iter().next());

                for m in monitors {
                    let path = self
                        .config
                        .library
                        .monitor_wallpapers
                        .get(&m.id)
                        .cloned()
                        .filter(|p| p.exists())
                        .or_else(|| fallback.clone());
                    if let Some(p) = path {
                        self.load_slot(&m.id, &p, animate);
                    }
                }
            }
        }
    }

    fn target_size_for_slot(&self, slot_id: &str) -> (u32, u32) {
        if slot_id == "__global__" {
            match self.config.display.multi_monitor_mode {
                MultiMonitorMode::Span => (self.layout.virtual_width, self.layout.virtual_height),
                _ => {
                    let max_w = self
                        .layout
                        .monitors
                        .iter()
                        .map(|m| m.width)
                        .max()
                        .unwrap_or(1920);
                    let max_h = self
                        .layout
                        .monitors
                        .iter()
                        .map(|m| m.height)
                        .max()
                        .unwrap_or(1080);
                    (max_w, max_h)
                }
            }
        } else if let Some(m) = self.layout.monitors.iter().find(|m| m.id == slot_id) {
            (m.width, m.height)
        } else {
            (1920, 1080)
        }
    }

    fn load_slot(&mut self, slot_id: &str, path: &Path, animate: bool) {
        if !path.exists() {
            log::warn!("Wallpaper path does not exist: {}", path.display());
            return;
        }
        let (tw, th) = self.target_size_for_slot(slot_id);
        let paused = self.effectively_paused();
        let wake = self.wake_callback();

        match playback::open_media(
            path,
            tw,
            th,
            self.config.video.fps_limit,
            self.config.video.hardware_decode,
            paused,
            wake,
        ) {
            Ok((active_media, initial_frame)) => {
                let transition_cfg = if animate {
                    Some(PendingTransition {
                        kind: self.config.display.transition,
                        direction: self.config.display.transition_direction,
                        duration_ms: self.config.display.transition_duration_ms,
                    })
                } else {
                    None
                };

                if let Some(frame) = initial_frame {
                    if let Some(renderer) = &mut self.renderer {
                        if let Some(pt) = &transition_cfg {
                            renderer.begin_transition(
                                slot_id,
                                pt.kind,
                                pt.direction,
                                pt.duration_ms,
                            );
                        }
                        upload_decoded(renderer, slot_id, &frame);
                        active_media.recycle_frame(frame);
                    }
                    let is_static = !active_media.is_dynamic();
                    self.slots.insert(
                        slot_id.to_string(),
                        MediaSlot {
                            media: active_media,
                            pending_transition: None,
                        },
                    );
                    if is_static {
                        self.memory_trim_due = Some(Instant::now() + Duration::from_millis(600));
                    }
                } else {
                    // Asynchronous first frame (video): defer begin_transition until Frame 1 arrives
                    // so there is zero black flicker during transition!
                    self.slots.insert(
                        slot_id.to_string(),
                        MediaSlot {
                            media: active_media,
                            pending_transition: transition_cfg,
                        },
                    );
                }
                self.sync_audio_source();
            }
            Err(e) => {
                log::error!("Failed to load wallpaper {}: {e}", path.display());
            }
        }
    }

    fn sync_audio_source(&mut self) {
        // Attach audio to the primary active video slot (if any)
        let primary_slot_key = match self.config.display.multi_monitor_mode {
            MultiMonitorMode::PerMonitor => self
                .layout
                .monitors
                .first()
                .map(|m| m.id.as_str())
                .unwrap_or("__global__"),
            _ => "__global__",
        };
        let (path, has_audio) = self
            .slots
            .get(primary_slot_key)
            .map(|s| s.media.video_audio_info())
            .unwrap_or((None, false));

        self.audio.set_media(path, has_audio);
        self.audio.set_muted(self.config.video.muted);
        self.audio.set_volume(self.config.video.volume);
        self.audio.set_paused(self.effectively_paused());
    }

    fn apply_wallpaper(&mut self, path: PathBuf, monitor_id: Option<String>) {
        if !path.exists() {
            return;
        }
        self.navigator.record_current(&path);
        self.last_auto_change = Instant::now();

        match self.config.display.multi_monitor_mode {
            MultiMonitorMode::PerMonitor => {
                if let Some(mid) = monitor_id {
                    self.config
                        .library
                        .monitor_wallpapers
                        .insert(mid.clone(), path.clone());
                    self.load_slot(&mid, &path, true);
                } else {
                    // Apply to primary monitor (or all monitors if no specific monitor chosen)
                    self.config.library.active_wallpaper = Some(path.clone());
                    let mids: Vec<String> =
                        self.layout.monitors.iter().map(|m| m.id.clone()).collect();
                    for mid in mids {
                        self.config
                            .library
                            .monitor_wallpapers
                            .insert(mid.clone(), path.clone());
                        self.load_slot(&mid, &path, true);
                    }
                }
            }
            MultiMonitorMode::Same | MultiMonitorMode::Span => {
                self.config.library.active_wallpaper = Some(path.clone());
                self.load_slot("__global__", &path, true);
            }
        }
        let _ = self.config.save();
        self.render_if_needed();
    }

    fn current_path_for_nav(&self, monitor_id: Option<&str>) -> Option<PathBuf> {
        if self.config.display.multi_monitor_mode == MultiMonitorMode::PerMonitor {
            if let Some(mid) = monitor_id {
                if let Some(p) = self.config.library.monitor_wallpapers.get(mid) {
                    return Some(p.clone());
                }
            }
        }
        self.config.library.active_wallpaper.clone()
    }

    fn switch_next(&mut self, monitor_id: Option<String>) {
        let cur = self.current_path_for_nav(monitor_id.as_deref());
        if let Some(next) = self.navigator.next(&self.config, cur.as_deref()) {
            self.apply_wallpaper(next, monitor_id);
        }
    }

    fn switch_prev(&mut self, monitor_id: Option<String>) {
        let cur = self.current_path_for_nav(monitor_id.as_deref());
        if let Some(prev) = self.navigator.previous(&self.config, cur.as_deref()) {
            self.apply_wallpaper(prev, monitor_id);
        }
    }

    fn switch_random(&mut self, monitor_id: Option<String>) {
        let cur = self.current_path_for_nav(monitor_id.as_deref());
        if let Some(rnd) = self.navigator.random(&self.config, cur.as_deref()) {
            self.apply_wallpaper(rnd, monitor_id);
        }
    }

    fn set_user_paused(&mut self, paused: bool) {
        self.user_paused = paused;
        self.sync_pause_state();
        self.refresh_tray();
    }

    fn sync_pause_state(&mut self) {
        let eff = self.effectively_paused();
        for slot in self.slots.values() {
            slot.media.set_paused(eff);
        }
        self.audio.set_paused(eff);
    }

    fn toggle_mute(&mut self) {
        self.config.video.muted = !self.config.video.muted;
        let _ = self.config.save();
        self.audio.set_muted(self.config.video.muted);
        self.refresh_tray();
    }

    fn refresh_tray(&mut self) {
        if let Some(tray) = &mut self.tray {
            tray.refresh_menu(
                self.config.general.language,
                self.user_paused,
                self.config.video.muted,
                self.config.display.favorites_only,
                &self.config.library.playlists,
                self.config.library.active_playlist_id.as_deref(),
            );
        }
    }

    fn set_active_playlist(&mut self, playlist_id: Option<String>) {
        self.config.library.active_playlist_id = playlist_id.filter(|id| {
            self.config
                .library
                .playlists
                .iter()
                .any(|p| p.id == *id)
        });
        let _ = self.config.save();
        self.refresh_tray();

        // If the newly activated playlist is non-empty and doesn't contain the current wallpaper,
        // switch immediately to its first wallpaper.
        let list = media::effective_playlist(&self.config);
        if let Some(first) = list.first() {
            let cur_in_list = self.config.library.active_wallpaper.as_ref().is_some_and(|c| {
                let ck = crate::config::normalize_key(c);
                list.iter().any(|p| crate::config::normalize_key(p) == ck)
            });
            if !cur_in_list {
                self.apply_wallpaper(first.clone(), None);
            }
        }
    }

    fn open_settings_window(&mut self) {
        // Check if settings process is already alive — restore & focus it instead of doing nothing.
        if let Some(child) = &mut self.settings_child {
            match child.try_wait() {
                Ok(None) => {
                    platform::focus_settings_window();
                    return;
                }
                _ => self.settings_child = None,
            }
        }
        if platform::focus_settings_window() {
            return;
        }
        if let Ok(exe) = std::env::current_exe() {
            let mut cmd = Command::new(exe);
            cmd.arg("--settings");
            platform::configure_background_command(&mut cmd);
            match cmd.spawn() {
                Ok(child) => self.settings_child = Some(child),
                Err(e) => log::error!("Failed to launch settings window: {e}"),
            }
        }
    }

    fn apply_new_config(&mut self, mut new_cfg: Config) {
        new_cfg.sanitize();
        let old = self.config.clone();

        if old.general.start_with_windows != new_cfg.general.start_with_windows {
            if let Err(e) = platform::set_autostart(new_cfg.general.start_with_windows) {
                log::warn!("Autostart update failed: {e}");
            }
        }

        let shortcuts_changed = old.shortcuts != new_cfg.shortcuts
            || old.library.wallpaper_shortcuts != new_cfg.library.wallpaper_shortcuts;
        let folders_changed = old.general.watched_folders != new_cfg.general.watched_folders;
        let mode_changed = old.display.multi_monitor_mode != new_cfg.display.multi_monitor_mode;
        let video_params_changed = old.video.fps_limit != new_cfg.video.fps_limit
            || old.video.hardware_decode != new_cfg.video.hardware_decode;
        let scale_changed = old.display.scale_mode != new_cfg.display.scale_mode;
        let tray_changed = old.general.language != new_cfg.general.language
            || old.video.muted != new_cfg.video.muted
            || old.display.favorites_only != new_cfg.display.favorites_only
            || old.library.playlists != new_cfg.library.playlists
            || old.library.active_playlist_id != new_cfg.library.active_playlist_id;

        let active_removed = old.library.active_wallpaper.is_some()
            && new_cfg.library.active_wallpaper.is_none();
        let monitor_wps_changed = old.library.monitor_wallpapers != new_cfg.library.monitor_wallpapers;

        self.config = new_cfg;
        let _ = self.config.save();

        if shortcuts_changed {
            if let Some(hk) = &mut self.hotkeys {
                hk.reload(&self.config);
            }
        }
        if folders_changed {
            media::sync_watched_folders(&mut self.config);
            let _ = self.config.save();
            self.rebuild_folder_watcher();
        }
        if mode_changed || video_params_changed || active_removed || monitor_wps_changed {
            self.slots.clear();
            if let Some(r) = &mut self.renderer {
                r.clear_all_slots();
            }
            self.restore_configured_wallpapers(false);
            self.sync_audio_source();
        }
        if scale_changed {
            if let Some(r) = &mut self.renderer {
                r.mark_dirty();
            }
        }

        self.audio.set_muted(self.config.video.muted);
        self.audio.set_volume(self.config.video.volume);
        if tray_changed {
            self.refresh_tray();
        }
        self.render_if_needed();
    }

    fn build_status(&self) -> DaemonStatus {
        DaemonStatus {
            config: self.config.clone(),
            monitors: self.layout.monitors.clone(),
            user_paused: self.user_paused,
            auto_pause_reason: self.auto_pause_reason,
            ffmpeg_available: is_ffmpeg_available(),
            portable_mode: platform::is_portable_mode(),
            hotkey_warnings: self
                .hotkeys
                .as_ref()
                .map(|h| h.warnings.clone())
                .unwrap_or_default(),
            wallpaper_hotkey_warnings: self
                .hotkeys
                .as_ref()
                .map(|h| h.wallpaper_warnings.clone())
                .unwrap_or_default(),
        }
    }

    fn drain_ipc(&mut self) {
        while let Ok(msg) = self.ipc_rx.try_recv() {
            let reply = match msg.command {
                IpcCommand::Ping => IpcResponse::Ok,
                IpcCommand::GetStatus => IpcResponse::Status(Box::new(self.build_status())),
                IpcCommand::OpenSettings => {
                    self.open_settings_window();
                    IpcResponse::Ok
                }
                IpcCommand::ReloadConfig => {
                    let loaded = Config::load();
                    self.apply_new_config(loaded);
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::ApplyConfig(cfg) => {
                    self.apply_new_config(*cfg);
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::SetWallpaper { path, monitor_id } => {
                    self.apply_wallpaper(path, monitor_id);
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::NextWallpaper { monitor_id } => {
                    self.switch_next(monitor_id);
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::PrevWallpaper { monitor_id } => {
                    self.switch_prev(monitor_id);
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::RandomWallpaper { monitor_id } => {
                    self.switch_random(monitor_id);
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::TogglePause => {
                    self.set_user_paused(!self.user_paused);
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::ToggleMute => {
                    self.toggle_mute();
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::SetVolume(vol) => {
                    self.config.video.volume = vol.clamp(0.0, 1.0);
                    self.audio.set_volume(self.config.video.volume);
                    // Debounce disk write while dragging slider to avoid SSD churn
                    self.config_save_due = Some(Instant::now() + Duration::from_millis(800));
                    IpcResponse::Ok
                }
                IpcCommand::SetActivePlaylist(pid) => {
                    self.set_active_playlist(pid);
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::PreviewTransition => {
                    let list = media::effective_playlist(&self.config);
                    if list.len() >= 2 {
                        self.switch_next(None);
                    } else if let Some(cur) = self.config.library.active_wallpaper.clone() {
                        self.apply_wallpaper(cur, None);
                    }
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::RescanFolders => {
                    media::sync_watched_folders(&mut self.config);
                    let _ = self.config.save();
                    IpcResponse::Status(Box::new(self.build_status()))
                }
                IpcCommand::Quit => {
                    self.quit_requested = true;
                    IpcResponse::Ok
                }
            };
            let _ = msg.reply.send(reply);
        }
    }

    fn poll_media_frames(&mut self) {
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        for (slot_id, slot) in &mut self.slots {
            if let Some(frame) = slot.media.poll_frame() {
                if let Some(pt) = slot.pending_transition.take() {
                    renderer.begin_transition(slot_id, pt.kind, pt.direction, pt.duration_ms);
                }
                upload_decoded(renderer, slot_id, &frame);
                slot.media.recycle_frame(frame);
            }
        }
    }

    fn render_if_needed(&mut self) {
        if let Some(renderer) = &mut self.renderer {
            if renderer.needs_render() {
                renderer.render(
                    &self.layout,
                    self.config.display.multi_monitor_mode,
                    self.config.display.scale_mode,
                );
            }
            let now_tr = renderer.has_active_transition();
            if self.was_transitioning && !now_tr {
                // Transition just finished and outgoing texture was dropped — schedule OS memory trim.
                self.memory_trim_due = Some(Instant::now() + Duration::from_millis(350));
            }
            self.was_transitioning = now_tr;
        }
    }

    fn run_housekeeping(&mut self) {
        let now = Instant::now();

        // 0. Flush any debounced config save (e.g. volume slider drag)
        if let Some(due) = self.config_save_due {
            if now >= due {
                self.config_save_due = None;
                let _ = self.config.save();
            }
        }

        // 0b. Reclaim dropped GPU staging buffers & trim OS working set when idle/settled
        if let Some(due) = self.memory_trim_due {
            let active_tr = self
                .renderer
                .as_ref()
                .is_some_and(|r| r.has_active_transition());
            if !active_tr && now >= due {
                self.memory_trim_due = None;
                if let Some(r) = &self.renderer {
                    r.poll_and_reclaim();
                }
                platform::trim_process_memory();
            }
        }

        // 1. Re-check monitors & desktop attachment every 3.5s (handles hotplug & explorer.exe restart
        //    without waking DWM or allocating monitor lists every second).
        if now.duration_since(self.last_layout_check) >= Duration::from_millis(3500) {
            self.last_layout_check = now;
            let new_layout = platform::detect_desktop_layout();
            if new_layout != self.layout {
                log::info!("Desktop monitor layout changed: {:?}", new_layout);
                self.layout = new_layout;
                if let Some(win) = &self.window {
                    let _ = platform::attach_wallpaper_window(win, &self.layout)
                        .map(|att| self.attachment = att);
                }
                if let Some(r) = &mut self.renderer {
                    r.resize(self.layout.virtual_width, self.layout.virtual_height);
                }
                self.render_if_needed();
            } else if let Some(win) = &self.window {
                platform::ensure_wallpaper_attached(win, &mut self.attachment, &self.layout);
            }
        }

        // 2. Auto-pause check every 1.2s ONLY while dynamic media (video / animated GIF/WebP) is active
        let has_dynamic = self.slots.values().any(|s| s.media.is_dynamic());
        if has_dynamic {
            if now.duration_since(self.last_autopause_check) >= Duration::from_millis(1200) {
                self.last_autopause_check = now;
                let hwnd = self
                    .window
                    .as_ref()
                    .map(|w| platform::raw_window_id(w))
                    .unwrap_or(0);
                let new_auto_pause = platform::check_auto_pause(
                    self.config.video.pause_on_fullscreen,
                    self.config.video.pause_on_lock,
                    self.config.video.pause_on_battery,
                    hwnd,
                );
                if new_auto_pause != self.auto_pause_reason {
                    log::info!("Auto-pause state changed: {:?}", new_auto_pause);
                    self.auto_pause_reason = new_auto_pause;
                    self.sync_pause_state();
                }
            }
        } else if self.auto_pause_reason.is_some() {
            self.auto_pause_reason = None;
        }

        // 3. Auto-change wallpaper timer
        if self.config.display.auto_change_enabled && self.auto_pause_reason.is_none() {
            let interval = Duration::from_secs(self.config.display.auto_change_seconds());
            if now.duration_since(self.last_auto_change) >= interval {
                self.last_auto_change = now;
                self.switch_next(None);
            }
        }

        // 4. Debounced folder watcher rescan
        if self.folder_sync_pending
            && now.duration_since(self.last_folder_sync) >= Duration::from_secs(1)
        {
            self.folder_sync_pending = false;
            self.last_folder_sync = now;
            let added = media::sync_watched_folders(&mut self.config);
            if added > 0 {
                log::info!("Folder watcher added {added} new wallpaper(s)");
                let _ = self.config.save();
            }
        }
    }

    fn handle_hotkey_action(&mut self, action: HotkeyAction) {
        match action {
            HotkeyAction::NextWallpaper => self.switch_next(None),
            HotkeyAction::PrevWallpaper => self.switch_prev(None),
            HotkeyAction::RandomWallpaper => self.switch_random(None),
            HotkeyAction::TogglePause => self.set_user_paused(!self.user_paused),
            HotkeyAction::ToggleMute => self.toggle_mute(),
            HotkeyAction::OpenSettings => self.open_settings_window(),
        }
    }

    #[cfg(target_os = "windows")]
    fn show_custom_tray_menu(&mut self) {
        use tray_menu::{TrayMenuAction, TrayMenuState};
        use windows::Win32::Foundation::HWND;

        let active_name = self
            .config
            .library
            .active_wallpaper
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("No wallpaper")
            .to_string();

        let state = TrayMenuState {
            language: self.config.general.language,
            active_wallpaper_name: active_name,
            total_wallpapers: self.config.library.items.len(),
            paused: self.user_paused,
            muted: self.config.video.muted,
            favorites_only: self.config.display.favorites_only,
            open_shortcut: self.config.shortcuts.open_settings.clone(),
            playlists: self.config.library.playlists.clone(),
            active_playlist_id: self.config.library.active_playlist_id.clone(),
        };

        let owner_raw = self
            .window
            .as_ref()
            .map(|w| platform::raw_window_id(w))
            .unwrap_or(0);
        let owner = HWND(owner_raw as *mut _);

        if let Some(action) = tray_menu::show_modern_tray_menu(owner, &state) {
            match action {
                TrayMenuAction::OpenSettings => self.open_settings_window(),
                TrayMenuAction::NextWallpaper => self.switch_next(None),
                TrayMenuAction::PrevWallpaper => self.switch_prev(None),
                TrayMenuAction::RandomWallpaper => self.switch_random(None),
                TrayMenuAction::SetActivePlaylist(pid) => self.set_active_playlist(pid),
                TrayMenuAction::TogglePause => self.set_user_paused(!self.user_paused),
                TrayMenuAction::ToggleMute => self.toggle_mute(),
                TrayMenuAction::ToggleFavoritesOnly => {
                    self.config.display.favorites_only = !self.config.display.favorites_only;
                    let _ = self.config.save();
                    self.refresh_tray();
                }
                TrayMenuAction::Quit => self.quit_requested = true,
            }
        }
    }

    fn handle_tray_menu(&mut self, id: MenuId) {
        let Some(tray) = &self.tray else { return };
        if let Some(target_pl) = tray.playlist_ids.get(&id).cloned() {
            self.set_active_playlist(target_pl);
            return;
        }
        if id == tray.id_open {
            self.open_settings_window();
        } else if id == tray.id_next {
            self.switch_next(None);
        } else if id == tray.id_prev {
            self.switch_prev(None);
        } else if id == tray.id_random {
            self.switch_random(None);
        } else if id == tray.id_pause {
            self.set_user_paused(!self.user_paused);
        } else if id == tray.id_mute {
            self.toggle_mute();
        } else if id == tray.id_fav_only {
            self.config.display.favorites_only = !self.config.display.favorites_only;
            let _ = self.config.save();
            self.refresh_tray();
        } else if id == tray.id_quit {
            self.quit_requested = true;
        }
    }
}

fn upload_decoded(renderer: &mut Renderer, slot_id: &str, frame: &DecodedFrame) {
    match frame {
        DecodedFrame::Rgba {
            width,
            height,
            data,
        } => {
            renderer.upload_frame(
                slot_id,
                FrameUpload::Rgba {
                    width: *width,
                    height: *height,
                    data,
                },
            );
        }
        DecodedFrame::Nv12 {
            width,
            height,
            data,
        } => {
            let y_len = (*width as usize) * (*height as usize);
            if data.len() >= y_len {
                renderer.upload_frame(
                    slot_id,
                    FrameUpload::Nv12 {
                        width: *width,
                        height: *height,
                        y_plane: &data[..y_len],
                        uv_plane: &data[y_len..],
                    },
                );
            }
        }
    }
}

impl ApplicationHandler<DaemonEvent> for DaemonApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.init_runtime(event_loop);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: DaemonEvent) {
        match event {
            DaemonEvent::WakeFrame => {
                self.poll_media_frames();
                self.render_if_needed();
            }
            DaemonEvent::IpcReady => {
                self.drain_ipc();
            }
            DaemonEvent::TrayMenu(id) => {
                self.handle_tray_menu(id);
            }
            DaemonEvent::TrayClick => {
                self.open_settings_window();
            }
            #[cfg(target_os = "windows")]
            DaemonEvent::TrayRightClick => {
                self.show_custom_tray_menu();
            }
            DaemonEvent::Hotkey(id) => {
                let action = self
                    .hotkeys
                    .as_ref()
                    .and_then(|h| h.id_to_action.get(&id).copied());
                if let Some(a) = action {
                    self.handle_hotkey_action(a);
                } else {
                    let wp = self
                        .hotkeys
                        .as_ref()
                        .and_then(|h| h.id_to_wallpaper.get(&id).cloned());
                    if let Some(path) = wp {
                        self.apply_wallpaper(path, None);
                    }
                }
            }
            DaemonEvent::FolderChanged => {
                self.folder_sync_pending = true;
            }
        }
    }

    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::Resized(size) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(size.width, size.height);
                }
                self.render_if_needed();
            }
            WindowEvent::RedrawRequested => {
                self.poll_media_frames();
                self.render_if_needed();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        platform::pump_os_events();
        self.drain_ipc();
        self.poll_media_frames();
        self.run_housekeeping();
        self.render_if_needed();

        if self.quit_requested {
            if self.config_save_due.take().is_some() {
                let _ = self.config.save();
            }
            // Ensure all child decoders & settings UI clean up cleanly
            self.slots.clear();
            self.audio.set_media(None, false);
            if let Some(mut child) = self.settings_child.take() {
                let _ = child.kill();
            }
            event_loop.exit();
            return;
        }

        let active_transition = self
            .renderer
            .as_ref()
            .is_some_and(|r| r.has_active_transition());

        if active_transition {
            // Smooth 60 fps transitions
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(16),
            ));
        } else {
            // Adaptive sleep: 1.2s when dynamic media / pending save / folder sync active,
            // or deep 3.5s sleep for static wallpapers so idle CPU stays near 0.0%.
            let has_dynamic = self.slots.values().any(|s| s.media.is_dynamic());
            let wake_interval = if self.folder_sync_pending
                || self.config_save_due.is_some()
                || self.memory_trim_due.is_some()
            {
                Duration::from_millis(500)
            } else if has_dynamic {
                Duration::from_millis(1200)
            } else {
                Duration::from_millis(3500)
            };
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wake_interval));
        }
    }
}
