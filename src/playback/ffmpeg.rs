use crate::platform;
use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct FfmpegPaths {
    pub ffmpeg: PathBuf,
    pub ffprobe: Option<PathBuf>,
}

static FFMPEG_CACHE: OnceLock<Option<FfmpegPaths>> = OnceLock::new();

pub fn find_ffmpeg() -> Option<&'static FfmpegPaths> {
    FFMPEG_CACHE.get_or_init(discover_ffmpeg).as_ref()
}

pub fn is_ffmpeg_available() -> bool {
    find_ffmpeg().is_some()
}

fn exe_name(base: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        format!("{base}.exe")
    }
    #[cfg(not(target_os = "windows"))]
    {
        base.to_string()
    }
}

fn discover_ffmpeg() -> Option<FfmpegPaths> {
    let ffmpeg_bin = exe_name("ffmpeg");
    let ffprobe_bin = exe_name("ffprobe");

    // 1. Check bundled / portable paths next to executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidates = [dir.join(&ffmpeg_bin), dir.join("bin").join(&ffmpeg_bin)];
            for cand in candidates {
                if cand.is_file() {
                    let probe = cand.with_file_name(&ffprobe_bin);
                    return Some(FfmpegPaths {
                        ffmpeg: cand,
                        ffprobe: probe.is_file().then_some(probe),
                    });
                }
            }
        }
    }

    // 2. Check system PATH
    let mut cmd = Command::new(&ffmpeg_bin);
    cmd.arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    platform::configure_background_command(&mut cmd);
    if cmd.status().is_ok_and(|s| s.success()) {
        let mut pcmd = Command::new(&ffprobe_bin);
        pcmd.arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        platform::configure_background_command(&mut pcmd);
        let ffprobe = pcmd
            .status()
            .is_ok_and(|s| s.success())
            .then(|| PathBuf::from(&ffprobe_bin));
        return Some(FfmpegPaths {
            ffmpeg: PathBuf::from(&ffmpeg_bin),
            ffprobe,
        });
    }

    None
}

#[derive(Debug, Clone)]
pub struct VideoMeta {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub has_audio: bool,
}

type VideoMetaCache = HashMap<(PathBuf, u64, u64), VideoMeta>;
static VIDEO_META_CACHE: OnceLock<Mutex<VideoMetaCache>> = OnceLock::new();

fn file_signature(path: &Path) -> Option<(PathBuf, u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some((path.to_path_buf(), meta.len(), mtime))
}

pub fn probe_video(path: &Path) -> VideoMeta {
    let fallback = VideoMeta {
        width: 1920,
        height: 1080,
        fps: 30.0,
        has_audio: false,
    };

    let sig = file_signature(path);
    if let Some(key) = &sig {
        if let Some(cache) = VIDEO_META_CACHE.get() {
            if let Ok(guard) = cache.lock() {
                if let Some(cached) = guard.get(key) {
                    return cached.clone();
                }
            }
        }
    }

    let Some(paths) = find_ffmpeg() else {
        return fallback;
    };
    let Some(ffprobe) = &paths.ffprobe else {
        return fallback;
    };

    // Single ffprobe invocation queries both primary video geometry/FPS and audio presence.
    let mut cmd = Command::new(ffprobe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type,width,height,r_frame_rate",
        "-of",
        "default=noprint_wrappers=1",
    ])
    .arg(path)
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    platform::configure_background_command(&mut cmd);

    let mut meta = fallback;
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut in_first_video = false;
            let mut seen_video = false;
            let mut cur_w: Option<u32> = None;
            let mut cur_h: Option<u32> = None;
            let mut cur_fps: Option<f32> = None;

            for line in text.lines() {
                let Some((k, v)) = line.trim().split_once('=') else {
                    continue;
                };
                match k {
                    "codec_type" => {
                        if v == "video" {
                            if !seen_video {
                                seen_video = true;
                                in_first_video = true;
                            } else {
                                in_first_video = false;
                            }
                        } else {
                            if v == "audio" {
                                meta.has_audio = true;
                            }
                            in_first_video = false;
                        }
                    }
                    "width" if in_first_video => {
                        if let Ok(w) = v.parse::<u32>() {
                            if w > 0 {
                                cur_w = Some(w);
                            }
                        }
                    }
                    "height" if in_first_video => {
                        if let Ok(h) = v.parse::<u32>() {
                            if h > 0 {
                                cur_h = Some(h);
                            }
                        }
                    }
                    "r_frame_rate" if in_first_video => {
                        if let Some(fps) = parse_fraction(v) {
                            cur_fps = Some(fps.clamp(1.0, 120.0));
                        }
                    }
                    _ => {}
                }
            }
            if let (Some(w), Some(h)) = (cur_w, cur_h) {
                meta.width = w;
                meta.height = h;
            }
            if let Some(fps) = cur_fps {
                meta.fps = fps;
            }
        }
    }

    if let Some(key) = sig {
        let cache = VIDEO_META_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= 256 {
                guard.clear();
            }
            guard.insert(key, meta.clone());
        }
    }

    meta
}

fn parse_fraction(s: &str) -> Option<f32> {
    if let Some((num, den)) = s.split_once('/') {
        let n: f32 = num.trim().parse().ok()?;
        let d: f32 = den.trim().parse().ok()?;
        if d > 0.0 {
            return Some(n / d);
        }
        None
    } else {
        s.trim().parse().ok()
    }
}

/// Compute NV12-safe (even) downscaled video dimensions that fit inside `max_w x max_h`
/// while preserving aspect ratio (never upscaling).
pub fn compute_target_video_size(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let sw = src_w.max(2) as f64;
    let sh = src_h.max(2) as f64;
    let mw = max_w.max(2) as f64;
    let mh = max_h.max(2) as f64;

    let scale = (mw / sw).min(mh / sh).min(1.0);
    let w = ((sw * scale).round() as u32).max(2) & !1;
    let h = ((sh * scale).round() as u32).max(2) & !1;
    (w.max(2), h.max(2))
}

/// Generate a crisp 16:9 center-cropped JPEG thumbnail for a video file using FFmpeg.
pub fn extract_video_thumbnail(
    video_path: &Path,
    dest_jpg: &Path,
    thumb_w: u32,
    thumb_h: u32,
) -> Result<(), String> {
    let paths = find_ffmpeg().ok_or_else(|| "FFmpeg not found".to_string())?;
    let vf = format!(
        "scale={thumb_w}:{thumb_h}:force_original_aspect_ratio=increase:flags=fast_bilinear,crop={thumb_w}:{thumb_h}"
    );
    let mut cmd = Command::new(&paths.ffmpeg);
    cmd.args(["-y", "-v", "error", "-ss", "00:00:01.000", "-i"])
        .arg(video_path)
        .args(["-frames:v", "1", "-vf", &vf, "-q:v", "5"])
        .arg(dest_jpg)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    platform::configure_background_command(&mut cmd);

    let status = cmd.status().map_err(|e| e.to_string())?;
    if status.success() && dest_jpg.exists() {
        return Ok(());
    }
    // Retry at 00:00:00 for very short clips (<1s)
    let mut retry = Command::new(&paths.ffmpeg);
    retry
        .args(["-y", "-v", "error", "-i"])
        .arg(video_path)
        .args(["-frames:v", "1", "-vf", &vf, "-q:v", "5"])
        .arg(dest_jpg)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    platform::configure_background_command(&mut retry);
    let status2 = retry.status().map_err(|e| e.to_string())?;
    if status2.success() && dest_jpg.exists() {
        Ok(())
    } else {
        Err("FFmpeg failed to extract video thumbnail".to_string())
    }
}

pub struct Nv12Frame {
    pub width: u32,
    pub height: u32,
    /// Contiguous NV12 buffer: `[0..w*h]` is Y plane, `[w*h..w*h*3/2]` is interleaved UV plane.
    pub data: Vec<u8>,
}

/// Asynchronous FFmpeg NV12 video stream with hardware decoding, seamless looping,
/// exact FPS pacing, zero-allocation double-buffered frame recycling, and automatic
/// process teardown during long pauses.
pub struct VideoPlayer {
    pub has_audio: bool,
    latest_frame: Arc<Mutex<Option<Nv12Frame>>>,
    recycle_buf: Arc<Mutex<Option<Vec<u8>>>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    active_child: Arc<Mutex<Option<Child>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl VideoPlayer {
    pub fn start(
        path: PathBuf,
        max_w: u32,
        max_h: u32,
        fps_limit: u32,
        hardware_decode: bool,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let ffmpeg_paths = find_ffmpeg().ok_or_else(|| "FFmpeg not installed".to_string())?;
        let ffmpeg_exe = ffmpeg_paths.ffmpeg.clone();

        let meta = probe_video(&path);
        let (out_w, out_h) = compute_target_video_size(meta.width, meta.height, max_w, max_h);
        let eff_fps = meta.fps.min(fps_limit.max(1) as f32).max(1.0);

        let latest_frame: Arc<Mutex<Option<Nv12Frame>>> = Arc::new(Mutex::new(None));
        let recycle_buf: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let active_child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));

        let lf = Arc::clone(&latest_frame);
        let rb = Arc::clone(&recycle_buf);
        let p_flag = Arc::clone(&paused);
        let s_flag = Arc::clone(&stop);
        let child_slot = Arc::clone(&active_child);

        let thread = std::thread::Builder::new()
            .name("vellum-video-decoder".to_string())
            .spawn(move || {
                run_video_loop(
                    &ffmpeg_exe,
                    &path,
                    out_w,
                    out_h,
                    eff_fps,
                    hardware_decode,
                    lf,
                    rb,
                    p_flag,
                    s_flag,
                    child_slot,
                    wake,
                );
            })
            .map_err(|e| format!("Failed to spawn video thread: {e}"))?;

        Ok(Self {
            has_audio: meta.has_audio,
            latest_frame,
            recycle_buf,
            paused,
            stop,
            active_child,
            thread: Some(thread),
        })
    }

    pub fn take_latest_frame(&self) -> Option<Nv12Frame> {
        self.latest_frame.lock().ok()?.take()
    }

    /// Return a consumed frame buffer back to the decoder thread so steady-state playback
    /// runs with zero per-frame heap allocations.
    pub fn recycle_buffer(&self, data: Vec<u8>) {
        if let Ok(mut guard) = self.recycle_buf.lock() {
            *guard = Some(data);
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.active_child.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_ffmpeg_decoder(
    ffmpeg_exe: &Path,
    video_path: &Path,
    out_w: u32,
    out_h: u32,
    eff_fps: f32,
    use_hwaccel: bool,
) -> Result<(Child, BufReader<std::process::ChildStdout>), String> {
    let mut cmd = Command::new(ffmpeg_exe);
    cmd.args(["-v", "error", "-nostdin", "-threads", "2"]);
    if use_hwaccel {
        cmd.args(["-hwaccel", platform::preferred_ffmpeg_hwaccel()]);
    }
    cmd.args(["-stream_loop", "-1", "-i"])
        .arg(video_path)
        .args([
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &format!(
                "fps={eff_fps:.3},scale={out_w}:{out_h}:flags=fast_bilinear,format=nv12"
            ),
            "-pix_fmt",
            "nv12",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    platform::configure_background_command(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn ffmpeg: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture ffmpeg stdout".to_string())?;
    Ok((child, BufReader::with_capacity(1024 * 1024, stdout)))
}

#[allow(clippy::too_many_arguments)]
fn run_video_loop(
    ffmpeg_exe: &Path,
    video_path: &Path,
    out_w: u32,
    out_h: u32,
    eff_fps: f32,
    mut use_hwaccel: bool,
    latest_frame: Arc<Mutex<Option<Nv12Frame>>>,
    recycle_buf: Arc<Mutex<Option<Vec<u8>>>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    active_child: Arc<Mutex<Option<Child>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let frame_bytes = (out_w as usize) * (out_h as usize) * 3 / 2;
    let frame_interval = Duration::from_secs_f64(1.0 / (eff_fps as f64).max(1.0));
    let long_pause_unload = Duration::from_secs(12);

    let mut showed_initial_frame = false;

    while !stop.load(Ordering::Relaxed) {
        // Wait while paused, but always decode at least the very first frame so switching
        // wallpapers while paused still displays the new video's opening frame.
        while showed_initial_frame && paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed)
        {
            std::thread::sleep(Duration::from_millis(80));
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }

        let (child, mut reader) =
            match spawn_ffmpeg_decoder(ffmpeg_exe, video_path, out_w, out_h, eff_fps, use_hwaccel) {
                Ok(v) => v,
                Err(e) => {
                    log::error!("FFmpeg spawn failed: {e}");
                    break;
                }
            };
        if let Ok(mut guard) = active_child.lock() {
            *guard = Some(child);
        }

        let mut buf = vec![0u8; frame_bytes];
        let mut frames_decoded: u64 = 0;
        let mut next_frame_due = Instant::now();
        let mut pause_started: Option<Instant> = None;

        while !stop.load(Ordering::Relaxed) {
            if showed_initial_frame && paused.load(Ordering::Relaxed) {
                let ps = *pause_started.get_or_insert_with(Instant::now);
                if ps.elapsed() >= long_pause_unload {
                    // Long pause: kill FFmpeg, drop buffers, and trim OS working set.
                    log::debug!("Long pause reached — unloading FFmpeg decoder");
                    if let Ok(mut g) = recycle_buf.lock() {
                        *g = None;
                    }
                    drop(buf);
                    platform::trim_process_memory();
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
                next_frame_due = Instant::now();
                continue;
            }
            pause_started = None;

            if reader.read_exact(&mut buf).is_err() {
                break;
            }
            frames_decoded += 1;
            showed_initial_frame = true;

            // Pace frame presentation to exact target FPS
            let now = Instant::now();
            if next_frame_due > now {
                std::thread::sleep(next_frame_due - now);
                next_frame_due += frame_interval;
            } else {
                next_frame_due = now + frame_interval;
            }

            if stop.load(Ordering::Relaxed) {
                break;
            }

            if let Ok(mut slot) = latest_frame.lock() {
                if let Some(mut old) = slot.take() {
                    if old.data.len() == buf.len() {
                        std::mem::swap(&mut old.data, &mut buf);
                        *slot = Some(old);
                    } else {
                        let next_buf = recycle_buf
                            .lock()
                            .ok()
                            .and_then(|mut g| g.take())
                            .filter(|v| v.len() == frame_bytes)
                            .unwrap_or_else(|| vec![0u8; frame_bytes]);
                        let ready = std::mem::replace(&mut buf, next_buf);
                        *slot = Some(Nv12Frame {
                            width: out_w,
                            height: out_h,
                            data: ready,
                        });
                    }
                } else {
                    let next_buf = recycle_buf
                        .lock()
                        .ok()
                        .and_then(|mut g| g.take())
                        .filter(|v| v.len() == frame_bytes)
                        .unwrap_or_else(|| vec![0u8; frame_bytes]);
                    let ready = std::mem::replace(&mut buf, next_buf);
                    *slot = Some(Nv12Frame {
                        width: out_w,
                        height: out_h,
                        data: ready,
                    });
                }
            }
            wake();
        }

        // Clean up child process
        if let Ok(mut guard) = active_child.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }

        if stop.load(Ordering::Relaxed) {
            break;
        }

        // If HW decode produced 0 frames, fall back automatically to software decode.
        if frames_decoded == 0 && use_hwaccel && !paused.load(Ordering::Relaxed) {
            log::warn!(
                "Hardware decode yielded 0 frames for {}; falling back to software decode",
                video_path.display()
            );
            use_hwaccel = false;
            continue;
        }

        // If we broke out because of a long pause, loop back to sleep until resumed;
        // if FFmpeg exited unexpectedly with 0 frames even on software decode, abort loop.
        if frames_decoded == 0 && !paused.load(Ordering::Relaxed) {
            log::error!("FFmpeg failed to decode video {}", video_path.display());
            break;
        }
    }
}
