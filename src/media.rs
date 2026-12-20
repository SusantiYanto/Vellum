use crate::config::{normalize_key, Config, PlaybackOrder};
use crate::platform;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "bmp", "webp", "gif", "tiff", "tif"];
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "webm", "mov", "avi"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Image,
    AnimatedImage,
    Video,
}

pub fn classify_path(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        return Some(MediaKind::Video);
    }
    if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        if (ext == "gif" || ext == "webp") && is_animated_image(path, &ext) {
            return Some(MediaKind::AnimatedImage);
        }
        return Some(MediaKind::Image);
    }
    None
}

/// Fast extension-only check for UI filtering and directory scanning without opening every file.
pub fn is_supported_media(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    IMAGE_EXTENSIONS.contains(&lower.as_str()) || VIDEO_EXTENSIONS.contains(&lower.as_str())
}

pub fn is_video_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    VIDEO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

fn is_animated_image(path: &Path, ext: &str) -> bool {
    use std::fs::File;
    use std::io::BufReader;
    let Ok(file) = File::open(path) else {
        return false;
    };
    if ext == "gif" {
        use image::AnimationDecoder;
        if let Ok(dec) = image::codecs::gif::GifDecoder::new(BufReader::new(file)) {
            let mut frames = dec.into_frames();
            if frames.next().is_some() && frames.next().is_some() {
                return true;
            }
        }
    } else if ext == "webp" {
        if let Ok(dec) = image::codecs::webp::WebPDecoder::new(BufReader::new(file)) {
            return dec.has_animation();
        }
    }
    false
}

/// Recursively scan a folder for supported media files.
pub fn scan_folder(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in WalkDir::new(dir)
        .follow_links(true)
        .max_depth(8)
        .into_iter()
        .flatten()
    {
        if entry.file_type().is_file() && is_supported_media(entry.path()) {
            found.push(entry.into_path());
        }
    }
    found.sort();
    found
}

/// Synchronize watched folders into `config.library.items`, returning how many new items were added.
pub fn sync_watched_folders(cfg: &mut Config) -> usize {
    let mut existing: HashSet<String> = cfg.library.items.iter().map(|p| normalize_key(p)).collect();
    let mut added = 0;

    let folders = cfg.general.watched_folders.clone();
    for folder in folders {
        if !folder.exists() {
            continue;
        }
        for file in scan_folder(&folder) {
            let key = normalize_key(&file);
            if existing.insert(key) {
                cfg.library.items.push(file);
                added += 1;
            }
        }
    }

    // Prune non-existent files from library items & playlists while keeping existing ones
    cfg.library.items.retain(|p| p.exists());
    for pl in &mut cfg.library.playlists {
        pl.items.retain(|p| p.exists());
    }
    cfg.library
        .wallpaper_shortcuts
        .retain(|ws| ws.path.exists());
    added
}

/// Fast content check (size + head/tail chunks) to avoid duplicating identical files on copy.
fn files_appear_identical(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    let len = ma.len();
    if len == 0 {
        return true;
    }
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let sample_len = (len as usize).min(64 * 1024);
    let mut ba = vec![0u8; sample_len];
    let mut bb = vec![0u8; sample_len];
    if fa.read_exact(&mut ba).is_err() || fb.read_exact(&mut bb).is_err() {
        return false;
    }
    ba == bb
}

/// Copy a chosen media file into Vellum's managed wallpapers directory (`<config_dir>/wallpapers`).
/// Reuses an existing identical copy or appends `_2`, `_3`, ... to avoid overwriting different files.
pub fn copy_into_vellum_folder(src: &Path) -> PathBuf {
    let dest_dir = platform::wallpapers_dir();
    if fs::create_dir_all(&dest_dir).is_err() {
        return src.to_path_buf();
    }

    // Already inside Vellum's managed wallpapers folder? Keep as-is.
    if let (Ok(c_src), Ok(c_dir)) = (fs::canonicalize(src), fs::canonicalize(&dest_dir)) {
        if c_src.starts_with(&c_dir) {
            return src.to_path_buf();
        }
    }

    let Some(file_name) = src.file_name() else {
        return src.to_path_buf();
    };
    let initial_dest = dest_dir.join(file_name);

    let target = if !initial_dest.exists() {
        initial_dest
    } else if files_appear_identical(src, &initial_dest) {
        return initial_dest;
    } else {
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("wallpaper");
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
        let mut idx = 2usize;
        loop {
            let candidate_name = if ext.is_empty() {
                format!("{stem}_{idx}")
            } else {
                format!("{stem}_{idx}.{ext}")
            };
            let cand = dest_dir.join(candidate_name);
            if !cand.exists() {
                break cand;
            }
            if files_appear_identical(src, &cand) {
                return cand;
            }
            idx += 1;
        }
    };

    match fs::copy(src, &target) {
        Ok(_) => {
            log::info!("Copied wallpaper into Vellum folder: {}", target.display());
            target
        }
        Err(err) => {
            log::warn!(
                "Failed to copy {} to {}: {err}; using original path",
                src.display(),
                target.display()
            );
            src.to_path_buf()
        }
    }
}

/// Return the effective playback playlist, honoring `active_playlist_id` and `favorites_only`.
pub fn effective_playlist(cfg: &Config) -> Vec<PathBuf> {
    let base: Vec<PathBuf> = if let Some(active_id) = &cfg.library.active_playlist_id {
        if let Some(pl) = cfg.library.playlists.iter().find(|p| &p.id == active_id) {
            pl.items.iter().filter(|p| p.exists()).cloned().collect()
        } else {
            cfg.library
                .items
                .iter()
                .filter(|p| p.exists())
                .cloned()
                .collect()
        }
    } else {
        cfg.library
            .items
            .iter()
            .filter(|p| p.exists())
            .cloned()
            .collect()
    };

    if cfg.display.favorites_only {
        let favs: Vec<PathBuf> = base
            .iter()
            .filter(|p| cfg.is_favorite(p))
            .cloned()
            .collect();
        if !favs.is_empty() {
            return favs;
        }
    }
    base
}

/// Tracks shuffle history so Next / Previous / Random never repeat back-to-back.
#[derive(Debug, Default)]
pub struct PlaylistNavigator {
    history: Vec<PathBuf>,
    cursor: usize,
}

impl PlaylistNavigator {
    pub fn record_current(&mut self, path: &Path) {
        if self.history.get(self.cursor).map(|p| p.as_path()) == Some(path) {
            return;
        }
        if !self.history.is_empty() && self.cursor + 1 < self.history.len() {
            self.history.truncate(self.cursor + 1);
        }
        self.history.push(path.to_path_buf());
        if self.history.len() > 256 {
            self.history.remove(0);
        }
        self.cursor = self.history.len().saturating_sub(1);
    }

    pub fn next(&mut self, cfg: &Config, current: Option<&Path>) -> Option<PathBuf> {
        let list = effective_playlist(cfg);
        if list.is_empty() {
            return None;
        }
        if list.len() == 1 {
            let p = list[0].clone();
            self.record_current(&p);
            return Some(p);
        }

        if cfg.display.playback_order == PlaybackOrder::Random {
            if self.cursor + 1 < self.history.len() {
                let candidate = self.history[self.cursor + 1].clone();
                if candidate.exists() {
                    self.cursor += 1;
                    return Some(candidate);
                }
            }
            return self.random(cfg, current);
        }

        let next_idx = match current {
            Some(cur) => {
                let key = normalize_key(cur);
                list.iter()
                    .position(|p| normalize_key(p) == key)
                    .map(|i| (i + 1) % list.len())
                    .unwrap_or(0)
            }
            None => 0,
        };
        let chosen = list[next_idx].clone();
        self.record_current(&chosen);
        Some(chosen)
    }

    pub fn previous(&mut self, cfg: &Config, current: Option<&Path>) -> Option<PathBuf> {
        let list = effective_playlist(cfg);
        if list.is_empty() {
            return None;
        }
        if list.len() == 1 {
            return Some(list[0].clone());
        }

        if cfg.display.playback_order == PlaybackOrder::Random && self.cursor > 0 {
            self.cursor -= 1;
            let prev = self.history[self.cursor].clone();
            if prev.exists() {
                return Some(prev);
            }
        }

        let prev_idx = match current {
            Some(cur) => {
                let key = normalize_key(cur);
                list.iter()
                    .position(|p| normalize_key(p) == key)
                    .map(|i| if i == 0 { list.len() - 1 } else { i - 1 })
                    .unwrap_or(0)
            }
            None => 0,
        };
        let chosen = list[prev_idx].clone();
        self.record_current(&chosen);
        Some(chosen)
    }

    pub fn random(&mut self, cfg: &Config, current: Option<&Path>) -> Option<PathBuf> {
        let list = effective_playlist(cfg);
        if list.is_empty() {
            return None;
        }
        if list.len() == 1 {
            let p = list[0].clone();
            self.record_current(&p);
            return Some(p);
        }
        let cur_key = current.map(normalize_key);
        let candidates: Vec<&PathBuf> = list
            .iter()
            .filter(|p| cur_key.as_deref() != Some(normalize_key(p).as_str()))
            .collect();
        let mut rng = rand::rng();
        let chosen = if candidates.is_empty() {
            list[rng.random_range(0..list.len())].clone()
        } else {
            candidates[rng.random_range(0..candidates.len())].clone()
        };
        self.record_current(&chosen);
        Some(chosen)
    }
}
