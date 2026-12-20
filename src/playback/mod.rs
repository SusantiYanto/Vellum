pub mod animated;
pub mod audio;
pub mod ffmpeg;
#[cfg(target_os = "windows")]
pub mod mf_video;

use crate::media::{classify_path, MediaKind};
use animated::AnimatedImagePlayer;
use ffmpeg::VideoPlayer;
use image::imageops::FilterType;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub enum DecodedFrame {
    Rgba {
        width: u32,
        height: u32,
        data: Vec<u8>,
    },
    Nv12 {
        width: u32,
        height: u32,
        data: Vec<u8>,
    },
}

pub enum VideoBackend {
    Ffmpeg(VideoPlayer),
    #[cfg(target_os = "windows")]
    MediaFoundation(mf_video::MfVideoPlayer),
}

pub enum ActiveMedia {
    StaticImage,
    AnimatedImage {
        player: AnimatedImagePlayer,
    },
    Video {
        path: PathBuf,
        backend: VideoBackend,
        has_audio: bool,
    },
}

impl ActiveMedia {
    pub fn is_dynamic(&self) -> bool {
        matches!(
            self,
            ActiveMedia::AnimatedImage { .. } | ActiveMedia::Video { .. }
        )
    }

    pub fn video_audio_info(&self) -> (Option<PathBuf>, bool) {
        match self {
            ActiveMedia::Video {
                path, has_audio, ..
            } => (Some(path.clone()), *has_audio),
            _ => (None, false),
        }
    }

    pub fn set_paused(&self, paused: bool) {
        match self {
            ActiveMedia::AnimatedImage { player } => player.set_paused(paused),
            ActiveMedia::Video { backend, .. } => match backend {
                VideoBackend::Ffmpeg(player) => player.set_paused(paused),
                #[cfg(target_os = "windows")]
                VideoBackend::MediaFoundation(player) => player.set_paused(paused),
            },
            ActiveMedia::StaticImage => {}
        }
    }

    pub fn poll_frame(&self) -> Option<DecodedFrame> {
        match self {
            ActiveMedia::AnimatedImage { player } => {
                player.take_latest_frame().map(|f| DecodedFrame::Rgba {
                    width: f.width,
                    height: f.height,
                    data: f.data,
                })
            }
            ActiveMedia::Video { backend, .. } => {
                let frame = match backend {
                    VideoBackend::Ffmpeg(player) => player.take_latest_frame(),
                    #[cfg(target_os = "windows")]
                    VideoBackend::MediaFoundation(player) => player.take_latest_frame(),
                };
                frame.map(|f| DecodedFrame::Nv12 {
                    width: f.width,
                    height: f.height,
                    data: f.data,
                })
            }
            ActiveMedia::StaticImage => None,
        }
    }

    pub fn recycle_frame(&self, frame: DecodedFrame) {
        if let (ActiveMedia::Video { backend, .. }, DecodedFrame::Nv12 { data, .. }) = (self, frame)
        {
            match backend {
                VideoBackend::Ffmpeg(player) => player.recycle_buffer(data),
                #[cfg(target_os = "windows")]
                VideoBackend::MediaFoundation(player) => player.recycle_buffer(data),
            }
        }
    }
}

/// Load a static image from disk and cap huge images to avoid unnecessary RAM/VRAM usage.
pub fn load_static_image(path: &Path, max_w: u32, max_h: u32) -> Result<DecodedFrame, String> {
    let img = image::ImageReader::open(path)
        .map_err(|e| format!("Failed to open image {}: {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("Failed to detect format {}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("Failed to decode image {}: {e}", path.display()))?;
    let cap_w = max_w.clamp(1280, 4096);
    let cap_h = max_h.clamp(720, 4096);
    let rgba = if img.width() > cap_w || img.height() > cap_h {
        img.resize(cap_w, cap_h, FilterType::Triangle).to_rgba8()
    } else {
        img.to_rgba8()
    };
    let width = rgba.width();
    let height = rgba.height();
    Ok(DecodedFrame::Rgba {
        width,
        height,
        data: rgba.into_raw(),
    })
}

/// Open any supported wallpaper (image, animated GIF/WebP, or video).
/// On Windows, MP4/MOV/M4V/WMV videos use the lightweight in-process Media Foundation
/// hardware decoder first (zero `ffmpeg.exe` child process), automatically falling back
/// to FFmpeg for MKV/WebM/AVI or any non-native codec.
pub fn open_media(
    path: &Path,
    target_w: u32,
    target_h: u32,
    fps_limit: u32,
    hardware_decode: bool,
    paused: bool,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<(ActiveMedia, Option<DecodedFrame>), String> {
    let kind = classify_path(path)
        .ok_or_else(|| format!("Unsupported media format: {}", path.display()))?;

    match kind {
        MediaKind::Image => {
            let frame = load_static_image(path, target_w, target_h)?;
            Ok((ActiveMedia::StaticImage, Some(frame)))
        }
        MediaKind::AnimatedImage => {
            let player = AnimatedImagePlayer::start(path.to_path_buf(), target_w, target_h, wake)?;
            player.set_paused(paused);
            Ok((ActiveMedia::AnimatedImage { player }, None))
        }
        MediaKind::Video => {
            #[cfg(target_os = "windows")]
            if mf_video::is_mf_candidate(path) {
                match mf_video::MfVideoPlayer::start(
                    path.to_path_buf(),
                    fps_limit,
                    hardware_decode,
                    Arc::clone(&wake),
                ) {
                    Ok((player, first)) => {
                        let has_audio = player.has_audio;
                        player.set_paused(paused);
                        return Ok((
                            ActiveMedia::Video {
                                path: path.to_path_buf(),
                                backend: VideoBackend::MediaFoundation(player),
                                has_audio,
                            },
                            Some(DecodedFrame::Nv12 {
                                width: first.width,
                                height: first.height,
                                data: first.data,
                            }),
                        ));
                    }
                    Err(e) => {
                        log::debug!(
                            "Native Media Foundation skipped for {}: {e}; falling back to FFmpeg",
                            path.display()
                        );
                    }
                }
            }

            let player = VideoPlayer::start(
                path.to_path_buf(),
                target_w,
                target_h,
                fps_limit,
                hardware_decode,
                wake,
            )?;
            let has_audio = player.has_audio;
            player.set_paused(paused);
            Ok((
                ActiveMedia::Video {
                    path: path.to_path_buf(),
                    backend: VideoBackend::Ffmpeg(player),
                    has_audio,
                },
                None,
            ))
        }
    }
}
