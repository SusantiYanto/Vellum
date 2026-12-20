use crate::media::is_video_extension;
use crate::playback::ffmpeg;
use crate::platform;
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

const THUMB_W: u32 = 320;
const THUMB_H: u32 = 180;
const MAX_GPU_THUMBS: usize = 240;

struct ReadyThumb {
    path: PathBuf,
    image: Option<ColorImage>,
}

pub struct ThumbnailCache {
    textures: HashMap<PathBuf, Option<TextureHandle>>,
    order: VecDeque<PathBuf>,
    in_flight: HashSet<PathBuf>,
    req_tx: Sender<PathBuf>,
    res_rx: Receiver<ReadyThumb>,
}

impl ThumbnailCache {
    pub fn new(ctx: Context) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<PathBuf>();
        let (res_tx, res_rx) = mpsc::channel::<ReadyThumb>();
        let shared_rx = Arc::new(Mutex::new(req_rx));

        let cache_dir = platform::cache_dir().join("thumbs");
        let _ = fs::create_dir_all(&cache_dir);

        // Two lightweight worker threads speed up video/4K thumbnail generation 2x without spiking CPU.
        for idx in 0..2 {
            let rx = Arc::clone(&shared_rx);
            let tx = res_tx.clone();
            let dir = cache_dir.clone();
            let worker_ctx = ctx.clone();
            std::thread::Builder::new()
                .name(format!("vellum-thumb-worker-{idx}"))
                .spawn(move || loop {
                    let path = {
                        let Ok(guard) = rx.lock() else { break };
                        match guard.recv() {
                            Ok(p) => p,
                            Err(_) => break,
                        }
                    };
                    let img = load_or_generate_thumb(&path, &dir);
                    let _ = tx.send(ReadyThumb { path, image: img });
                    worker_ctx.request_repaint();
                })
                .ok();
        }

        Self {
            textures: HashMap::new(),
            order: VecDeque::new(),
            in_flight: HashSet::new(),
            req_tx,
            res_rx,
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        while let Ok(ready) = self.res_rx.try_recv() {
            self.in_flight.remove(&ready.path);
            let handle = ready.image.map(|color_img| {
                ctx.load_texture(
                    format!("thumb:{}", ready.path.display()),
                    color_img,
                    TextureOptions::LINEAR,
                )
            });
            if !self.textures.contains_key(&ready.path) {
                self.order.push_back(ready.path.clone());
            }
            self.textures.insert(ready.path, handle);

            // Bound GPU texture count for very large libraries (e.g. 1,000+ wallpapers).
            while self.textures.len() > MAX_GPU_THUMBS {
                if let Some(oldest) = self.order.pop_front() {
                    self.textures.remove(&oldest);
                } else {
                    break;
                }
            }
        }
    }

    pub fn get_or_request(&mut self, path: &Path) -> Option<&TextureHandle> {
        if let Some(entry) = self.textures.get(path) {
            return entry.as_ref();
        }
        if !self.in_flight.contains(path) {
            self.in_flight.insert(path.to_path_buf());
            let _ = self.req_tx.send(path.to_path_buf());
        }
        None
    }

    pub fn is_loading(&self, path: &Path) -> bool {
        self.in_flight.contains(path)
    }

    pub fn has_in_flight(&self) -> bool {
        !self.in_flight.is_empty()
    }
}

fn cache_file_for(path: &Path, cache_dir: &Path) -> PathBuf {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "v2-16x9".hash(&mut hasher);
    path.to_string_lossy().hash(&mut hasher);
    if let Ok(meta) = fs::metadata(path) {
        meta.len().hash(&mut hasher);
        if let Ok(mtime) = meta.modified() {
            if let Ok(d) = mtime.duration_since(std::time::UNIX_EPOCH) {
                d.as_secs().hash(&mut hasher);
            }
        }
    }
    cache_dir.join(format!("{:016x}.jpg", hasher.finish()))
}

fn load_or_generate_thumb(path: &Path, cache_dir: &Path) -> Option<ColorImage> {
    let cached = cache_file_for(path, cache_dir);
    if cached.exists() {
        if let Ok(img) = image::open(&cached) {
            return Some(dynamic_to_color_image(img));
        }
    }

    if is_video_extension(path) {
        if ffmpeg::extract_video_thumbnail(path, &cached, THUMB_W, THUMB_H).is_ok() {
            if let Ok(img) = image::open(&cached) {
                return Some(dynamic_to_color_image(img));
            }
        }
        return None;
    }

    // Image / GIF / WebP thumbnail (with format sniffing for misnamed extensions)
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let thumb = img.resize_to_fill(THUMB_W, THUMB_H, FilterType::Triangle);
    let _ = thumb.to_rgb8().save(&cached);
    Some(dynamic_to_color_image(thumb))
}

fn dynamic_to_color_image(img: image::DynamicImage) -> ColorImage {
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}
