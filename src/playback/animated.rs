use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Streams animated GIF or animated WebP one frame at a time with resolution capping
/// so large animations never blow up RAM or VRAM.
pub struct AnimatedImagePlayer {
    latest_frame: Arc<Mutex<Option<RgbaFrame>>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl AnimatedImagePlayer {
    pub fn start(
        path: PathBuf,
        max_w: u32,
        max_h: u32,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let latest_frame: Arc<Mutex<Option<RgbaFrame>>> = Arc::new(Mutex::new(None));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let lf = Arc::clone(&latest_frame);
        let p_flag = Arc::clone(&paused);
        let s_flag = Arc::clone(&stop);

        let cap_w = max_w.clamp(1280, 4096);
        let cap_h = max_h.clamp(720, 4096);

        let thread = std::thread::Builder::new()
            .name("vellum-anim-decoder".to_string())
            .spawn(move || {
                run_animation_loop(&path, cap_w, cap_h, lf, p_flag, s_flag, wake);
            })
            .map_err(|e| format!("Failed to spawn animation thread: {e}"))?;

        Ok(Self {
            latest_frame,
            paused,
            stop,
            thread: Some(thread),
        })
    }

    pub fn take_latest_frame(&self) -> Option<RgbaFrame> {
        self.latest_frame.lock().ok()?.take()
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }
}

impl Drop for AnimatedImagePlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn run_animation_loop(
    path: &Path,
    cap_w: u32,
    cap_h: u32,
    latest_frame: Arc<Mutex<Option<RgbaFrame>>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let mut showed_first = false;

    while !stop.load(Ordering::Relaxed) {
        while showed_first && paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(80));
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }

        let Ok(file) = File::open(path) else {
            break;
        };
        let reader = BufReader::new(file);

        let mut decoded_any = false;
        if ext == "gif" {
            if let Ok(decoder) = image::codecs::gif::GifDecoder::new(reader) {
                for frame_res in decoder.into_frames() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(frame) = frame_res else { break };
                    decoded_any = true;
                    showed_first = true;
                    present_frame(frame, cap_w, cap_h, &latest_frame, &paused, &stop, &wake);
                }
            }
        } else if ext == "webp" {
            if let Ok(decoder) = image::codecs::webp::WebPDecoder::new(reader) {
                for frame_res in decoder.into_frames() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(frame) = frame_res else { break };
                    decoded_any = true;
                    showed_first = true;
                    present_frame(frame, cap_w, cap_h, &latest_frame, &paused, &stop, &wake);
                }
            }
        }

        if !decoded_any {
            break;
        }
    }
}

fn present_frame(
    frame: image::Frame,
    cap_w: u32,
    cap_h: u32,
    latest_frame: &Arc<Mutex<Option<RgbaFrame>>>,
    paused: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) {
    let (num, den) = frame.delay().numer_denom_ms();
    let delay_ms = num.checked_div(den).unwrap_or(100).max(16);
    let delay = Duration::from_millis(delay_ms as u64);

    let raw_img = frame.into_buffer();
    let img = if raw_img.width() > cap_w || raw_img.height() > cap_h {
        DynamicImage::ImageRgba8(raw_img)
            .resize(cap_w, cap_h, FilterType::Triangle)
            .to_rgba8()
    } else {
        raw_img
    };
    let width = img.width();
    let height = img.height();
    let data = img.into_raw();

    if let Ok(mut slot) = latest_frame.lock() {
        *slot = Some(RgbaFrame {
            width,
            height,
            data,
        });
    }
    wake();

    let mut remaining = delay;
    while !remaining.is_zero() && !stop.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(80));
            continue;
        }
        let step = remaining.min(Duration::from_millis(25));
        let before = Instant::now();
        std::thread::sleep(step);
        remaining = remaining.saturating_sub(before.elapsed());
    }
}
