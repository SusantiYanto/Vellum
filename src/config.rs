use crate::platform;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Indonesian,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScaleMode {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MultiMonitorMode {
    #[default]
    Same,
    PerMonitor,
    Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransitionType {
    None,
    #[default]
    Fade,
    Slide,
    Zoom,
    CircleReveal,
    Wipe,
    Dissolve,
    // Geometric & Architectural
    AngledWipe,
    OuterShrink,
    ClockWipe,
    DiamondReveal,
    SplitCurtain,
    Blinds,
    GridFlip,
    Hexagonalize,
    // Fluid, Organic & Optical
    WaveWipe,
    Ripple,
    Swirl,
    Morph,
    Burn,
    InkBleed,
    LensBlur,
    ZoomBlur,
    // 3D Perspective & Physical
    CubeRotate,
    PageCurl,
    Doorway,
    Pinwheel,
    // Stylized, Retro & Glitch
    Glitch,
    Pixelate,
    DoomMelt,
    Kaleidoscope,
    Random,
}

impl TransitionType {
    #[allow(dead_code)]
    pub const ALL: [TransitionType; 32] = [
        TransitionType::None,
        TransitionType::Random,
        // Classic
        TransitionType::Fade,
        TransitionType::Slide,
        TransitionType::Zoom,
        TransitionType::Wipe,
        TransitionType::AngledWipe,
        // Geometric
        TransitionType::CircleReveal,
        TransitionType::OuterShrink,
        TransitionType::ClockWipe,
        TransitionType::DiamondReveal,
        TransitionType::SplitCurtain,
        TransitionType::Blinds,
        TransitionType::GridFlip,
        TransitionType::Hexagonalize,
        // Fluid & Optical
        TransitionType::WaveWipe,
        TransitionType::Ripple,
        TransitionType::Swirl,
        TransitionType::Morph,
        TransitionType::Burn,
        TransitionType::InkBleed,
        TransitionType::LensBlur,
        TransitionType::ZoomBlur,
        // 3D & Physical
        TransitionType::CubeRotate,
        TransitionType::PageCurl,
        TransitionType::Doorway,
        TransitionType::Pinwheel,
        // Stylized & Retro
        TransitionType::Dissolve,
        TransitionType::Glitch,
        TransitionType::Pixelate,
        TransitionType::DoomMelt,
        TransitionType::Kaleidoscope,
    ];

    pub const CONCRETE: [TransitionType; 30] = [
        TransitionType::Fade,
        TransitionType::Slide,
        TransitionType::Zoom,
        TransitionType::CircleReveal,
        TransitionType::Wipe,
        TransitionType::Dissolve,
        TransitionType::AngledWipe,
        TransitionType::OuterShrink,
        TransitionType::ClockWipe,
        TransitionType::DiamondReveal,
        TransitionType::SplitCurtain,
        TransitionType::Blinds,
        TransitionType::GridFlip,
        TransitionType::Hexagonalize,
        TransitionType::WaveWipe,
        TransitionType::Ripple,
        TransitionType::Swirl,
        TransitionType::Morph,
        TransitionType::Burn,
        TransitionType::InkBleed,
        TransitionType::LensBlur,
        TransitionType::ZoomBlur,
        TransitionType::CubeRotate,
        TransitionType::PageCurl,
        TransitionType::Doorway,
        TransitionType::Pinwheel,
        TransitionType::Glitch,
        TransitionType::Pixelate,
        TransitionType::DoomMelt,
        TransitionType::Kaleidoscope,
    ];

    pub fn supports_direction(self) -> bool {
        matches!(
            self,
            TransitionType::Slide
                | TransitionType::Wipe
                | TransitionType::AngledWipe
                | TransitionType::WaveWipe
                | TransitionType::SplitCurtain
                | TransitionType::Blinds
                | TransitionType::CubeRotate
                | TransitionType::Random
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransitionDirection {
    Left,
    #[default]
    Right,
    Up,
    Down,
    Random,
}

impl TransitionDirection {
    #[allow(dead_code)]
    pub const ALL: [TransitionDirection; 5] = [
        TransitionDirection::Left,
        TransitionDirection::Right,
        TransitionDirection::Up,
        TransitionDirection::Down,
        TransitionDirection::Random,
    ];

    pub const CONCRETE: [TransitionDirection; 4] = [
        TransitionDirection::Left,
        TransitionDirection::Right,
        TransitionDirection::Up,
        TransitionDirection::Down,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackOrder {
    #[default]
    Sequential,
    Random,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IntervalUnit {
    #[default]
    Minutes,
    Hours,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GeneralConfig {
    pub start_with_windows: bool,
    pub language: Language,
    pub watched_folders: Vec<PathBuf>,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            language: Language::English,
            watched_folders: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DisplayConfig {
    pub scale_mode: ScaleMode,
    pub multi_monitor_mode: MultiMonitorMode,
    pub transition: TransitionType,
    pub transition_direction: TransitionDirection,
    pub transition_duration_ms: u32,
    pub auto_change_enabled: bool,
    pub auto_change_interval: u32,
    pub auto_change_unit: IntervalUnit,
    pub playback_order: PlaybackOrder,
    pub favorites_only: bool,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            scale_mode: ScaleMode::Fill,
            multi_monitor_mode: MultiMonitorMode::Same,
            transition: TransitionType::Fade,
            transition_direction: TransitionDirection::Right,
            transition_duration_ms: 800,
            auto_change_enabled: false,
            auto_change_interval: 15,
            auto_change_unit: IntervalUnit::Minutes,
            playback_order: PlaybackOrder::Sequential,
            favorites_only: false,
        }
    }
}

impl DisplayConfig {
    pub fn auto_change_seconds(&self) -> u64 {
        let val = self.auto_change_interval.max(1) as u64;
        match self.auto_change_unit {
            IntervalUnit::Minutes => val * 60,
            IntervalUnit::Hours => val * 3600,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct VideoConfig {
    pub muted: bool,
    pub volume: f32,
    pub fps_limit: u32,
    pub hardware_decode: bool,
    pub pause_on_fullscreen: bool,
    pub pause_on_lock: bool,
    pub pause_on_battery: bool,
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            muted: true,
            volume: 0.5,
            fps_limit: 30,
            hardware_decode: true,
            pause_on_fullscreen: true,
            pause_on_lock: true,
            pause_on_battery: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ShortcutsConfig {
    pub next_wallpaper: String,
    pub prev_wallpaper: String,
    pub random_wallpaper: String,
    pub toggle_pause: String,
    pub toggle_mute: String,
    pub open_settings: String,
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            next_wallpaper: "Ctrl+Alt+Right".to_string(),
            prev_wallpaper: "Ctrl+Alt+Left".to_string(),
            random_wallpaper: "Ctrl+Alt+R".to_string(),
            toggle_pause: "Ctrl+Alt+Space".to_string(),
            toggle_mute: "Ctrl+Alt+M".to_string(),
            open_settings: "Ctrl+Alt+W".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub items: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WallpaperShortcut {
    pub path: PathBuf,
    pub shortcut: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct LibraryConfig {
    pub items: Vec<PathBuf>,
    pub favorites: Vec<PathBuf>,
    pub playlists: Vec<Playlist>,
    pub active_playlist_id: Option<String>,
    pub wallpaper_shortcuts: Vec<WallpaperShortcut>,
    pub active_wallpaper: Option<PathBuf>,
    pub monitor_wallpapers: HashMap<String, PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub display: DisplayConfig,
    pub video: VideoConfig,
    pub shortcuts: ShortcutsConfig,
    pub library: LibraryConfig,
}

impl Config {
    pub fn config_path() -> PathBuf {
        platform::config_dir().join("config.toml")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            match toml::from_str::<Config>(&text) {
                Ok(mut cfg) => {
                    cfg.sanitize();
                    return cfg;
                }
                Err(err) => {
                    log::error!("Failed to parse config at {}: {err}", path.display());
                    let backup = path.with_extension("toml.bak");
                    let _ = fs::copy(&path, &backup);
                    log::warn!("Backed up unreadable config to {}", backup.display());
                }
            }
        }
        let mut cfg = Self::default();
        cfg.general.start_with_windows = platform::is_autostart_enabled();
        let _ = cfg.save();
        cfg
    }

    pub fn sanitize(&mut self) {
        self.display.transition_duration_ms =
            self.display.transition_duration_ms.clamp(300, 2000);
        self.display.auto_change_interval = self.display.auto_change_interval.max(1);
        self.video.volume = self.video.volume.clamp(0.0, 1.0);
        if self.video.fps_limit != 30 && self.video.fps_limit != 60 {
            self.video.fps_limit = 30;
        }
        // Deduplicate items preserving order
        let mut seen = std::collections::HashSet::new();
        self.library
            .items
            .retain(|p| seen.insert(normalize_key(p)));
        let mut seen_fav = std::collections::HashSet::new();
        self.library
            .favorites
            .retain(|p| seen_fav.insert(normalize_key(p)));
        let mut seen_dir = std::collections::HashSet::new();
        self.general
            .watched_folders
            .retain(|p| seen_dir.insert(normalize_key(p)));

        // Deduplicate playlist IDs and items within each playlist
        let mut seen_pl = std::collections::HashSet::new();
        self.library.playlists.retain(|pl| {
            !pl.id.trim().is_empty() && !pl.name.trim().is_empty() && seen_pl.insert(pl.id.clone())
        });
        for pl in &mut self.library.playlists {
            let mut seen_items = std::collections::HashSet::new();
            pl.items.retain(|p| seen_items.insert(normalize_key(p)));
        }
        if let Some(active_id) = &self.library.active_playlist_id {
            if !self.library.playlists.iter().any(|pl| &pl.id == active_id) {
                self.library.active_playlist_id = None;
            }
        }

        // Deduplicate wallpaper shortcuts by path and drop empty bindings
        let mut seen_ws = std::collections::HashSet::new();
        self.library.wallpaper_shortcuts.retain(|ws| {
            !ws.shortcut.trim().is_empty() && seen_ws.insert(normalize_key(&ws.path))
        });
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let serialized = toml::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, serialized).map_err(|e| format!("Failed to write temp config: {e}"))?;
        if fs::rename(&tmp, &path).is_err() {
            // Fallback on Windows if destination is temporarily locked
            fs::write(&path, fs::read(&tmp).unwrap_or_default())
                .map_err(|e| format!("Failed to save config: {e}"))?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        let key = normalize_key(path);
        self.library
            .favorites
            .iter()
            .any(|p| normalize_key(p) == key)
    }

    pub fn toggle_favorite(&mut self, path: &Path) -> bool {
        let key = normalize_key(path);
        if let Some(pos) = self
            .library
            .favorites
            .iter()
            .position(|p| normalize_key(p) == key)
        {
            self.library.favorites.remove(pos);
            false
        } else {
            self.library.favorites.push(path.to_path_buf());
            true
        }
    }

    pub fn create_playlist(&mut self, name: &str) -> Option<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let base_slug: String = trimmed
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let slug = base_slug.trim_matches('-');
        let prefix = if slug.is_empty() { "playlist" } else { slug };
        let mut id = prefix.to_string();
        let mut n = 2usize;
        while self.library.playlists.iter().any(|p| p.id == id) {
            id = format!("{prefix}-{n}");
            n += 1;
        }
        self.library.playlists.push(Playlist {
            id: id.clone(),
            name: trimmed.to_string(),
            items: Vec::new(),
        });
        Some(id)
    }

    pub fn delete_playlist(&mut self, playlist_id: &str) {
        self.library.playlists.retain(|p| p.id != playlist_id);
        if self.library.active_playlist_id.as_deref() == Some(playlist_id) {
            self.library.active_playlist_id = None;
        }
    }

    pub fn rename_playlist(&mut self, playlist_id: &str, new_name: &str) {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(pl) = self.library.playlists.iter_mut().find(|p| p.id == playlist_id) {
            pl.name = trimmed.to_string();
        }
    }

    pub fn is_in_playlist(&self, playlist_id: &str, path: &Path) -> bool {
        let key = normalize_key(path);
        self.library
            .playlists
            .iter()
            .find(|p| p.id == playlist_id)
            .is_some_and(|pl| pl.items.iter().any(|item| normalize_key(item) == key))
    }

    pub fn toggle_in_playlist(&mut self, playlist_id: &str, path: &Path) -> bool {
        let key = normalize_key(path);
        let Some(pl) = self.library.playlists.iter_mut().find(|p| p.id == playlist_id) else {
            return false;
        };
        if let Some(pos) = pl.items.iter().position(|item| normalize_key(item) == key) {
            pl.items.remove(pos);
            false
        } else {
            pl.items.push(path.to_path_buf());
            true
        }
    }

    pub fn add_to_playlist(&mut self, playlist_id: &str, path: &Path) {
        let key = normalize_key(path);
        if let Some(pl) = self.library.playlists.iter_mut().find(|p| p.id == playlist_id) {
            if !pl.items.iter().any(|item| normalize_key(item) == key) {
                pl.items.push(path.to_path_buf());
            }
        }
    }

    pub fn get_wallpaper_shortcut(&self, path: &Path) -> Option<&str> {
        let key = normalize_key(path);
        self.library
            .wallpaper_shortcuts
            .iter()
            .find(|ws| normalize_key(&ws.path) == key)
            .map(|ws| ws.shortcut.as_str())
    }

    pub fn set_wallpaper_shortcut(&mut self, path: &Path, shortcut: Option<String>) {
        let key = normalize_key(path);
        self.library
            .wallpaper_shortcuts
            .retain(|ws| normalize_key(&ws.path) != key);
        if let Some(spec) = shortcut {
            let trimmed = spec.trim();
            if !trimmed.is_empty() {
                self.library.wallpaper_shortcuts.push(WallpaperShortcut {
                    path: path.to_path_buf(),
                    shortcut: trimmed.to_string(),
                });
            }
        }
    }

    pub fn remove_wallpaper(&mut self, path: &Path) {
        let key = normalize_key(path);
        self.library.items.retain(|p| normalize_key(p) != key);
        self.library.favorites.retain(|p| normalize_key(p) != key);
        for pl in &mut self.library.playlists {
            pl.items.retain(|p| normalize_key(p) != key);
        }
        self.library
            .wallpaper_shortcuts
            .retain(|ws| normalize_key(&ws.path) != key);
        if self
            .library
            .active_wallpaper
            .as_ref()
            .is_some_and(|p| normalize_key(p) == key)
        {
            self.library.active_wallpaper = None;
        }
        self.library
            .monitor_wallpapers
            .retain(|_, p| normalize_key(p) != key);
    }
}

pub fn normalize_key(path: &Path) -> String {
    #[cfg(target_os = "windows")]
    {
        path.to_string_lossy().replace('/', "\\").to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        path.to_string_lossy().into_owned()
    }
}
