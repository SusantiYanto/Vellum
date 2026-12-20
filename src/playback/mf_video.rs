#![cfg(target_os = "windows")]

use crate::playback::ffmpeg::Nv12Frame;
use crate::platform;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, PCWSTR, PROPVARIANT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType, IMFSample,
    IMFSourceReader, MFCreateAttributes, MFCreateDXGIDeviceManager, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFShutdown, MFStartup, MFVideoFormat_NV12, MFMediaType_Video,
    MFSTARTUP_LITE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
    MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// Returns true for container extensions that Windows Media Foundation handles natively
/// with hardware acceleration (D3D11/DXVA) out of the box.
pub fn is_mf_candidate(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "m4v" | "mov" | "wmv"
    )
}

/// Native in-process Windows Media Foundation hardware video decoder.
/// Eliminates the external `ffmpeg.exe` child process for MP4/MOV videos,
/// cutting RAM by ~40–90 MB and delivering near-instant startup with NV12 GPU output.
pub struct MfVideoPlayer {
    pub has_audio: bool,
    latest_frame: Arc<Mutex<Option<Nv12Frame>>>,
    recycle_buf: Arc<Mutex<Option<Vec<u8>>>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct InitOutcome {
    has_audio: bool,
    first_frame: Nv12Frame,
}

impl MfVideoPlayer {
    /// Attempt to start native Media Foundation decoding and verify Frame 1 decodes cleanly.
    /// Returns `Err` on any unsupported codec so the caller can seamlessly fall back to FFmpeg.
    pub fn start(
        path: PathBuf,
        fps_limit: u32,
        hardware_decode: bool,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, Nv12Frame), String> {
        let latest_frame: Arc<Mutex<Option<Nv12Frame>>> = Arc::new(Mutex::new(None));
        let recycle_buf: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let (init_tx, init_rx) = mpsc::sync_channel::<Result<InitOutcome, String>>(1);

        let lf = Arc::clone(&latest_frame);
        let rb = Arc::clone(&recycle_buf);
        let p_flag = Arc::clone(&paused);
        let s_flag = Arc::clone(&stop);

        let thread = std::thread::Builder::new()
            .name("vellum-mf-decoder".to_string())
            .spawn(move || {
                run_mf_loop(
                    &path,
                    fps_limit,
                    hardware_decode,
                    init_tx,
                    lf,
                    rb,
                    p_flag,
                    s_flag,
                    wake,
                );
            })
            .map_err(|e| format!("Failed to spawn MF decoder thread: {e}"))?;

        match init_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(outcome)) => Ok((
                Self {
                    has_audio: outcome.has_audio,
                    latest_frame,
                    recycle_buf,
                    paused,
                    stop,
                    thread: Some(thread),
                },
                outcome.first_frame,
            )),
            Ok(Err(err)) => {
                stop.store(true, Ordering::SeqCst);
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                stop.store(true, Ordering::SeqCst);
                // Detach slow init thread rather than blocking caller
                Err("Media Foundation init timed out".to_string())
            }
        }
    }

    pub fn take_latest_frame(&self) -> Option<Nv12Frame> {
        self.latest_frame.lock().ok()?.take()
    }

    pub fn recycle_buffer(&self, data: Vec<u8>) {
        if let Ok(mut guard) = self.recycle_buf.lock() {
            *guard = Some(data);
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }
}

impl Drop for MfVideoPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

struct ComMfGuard {
    com_inited: bool,
    mf_inited: bool,
}

impl ComMfGuard {
    fn new() -> Result<Self, String> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let com_inited = hr.is_ok();
            MFStartup(MF_VERSION, MFSTARTUP_LITE)
                .map_err(|e| format!("MFStartup failed: {e}"))?;
            Ok(Self {
                com_inited,
                mf_inited: true,
            })
        }
    }
}

impl Drop for ComMfGuard {
    fn drop(&mut self) {
        unsafe {
            if self.mf_inited {
                let _ = MFShutdown();
            }
            if self.com_inited {
                CoUninitialize();
            }
        }
    }
}

struct MfReaderSession {
    reader: IMFSourceReader,
    _d3d_device: Option<ID3D11Device>,
    _dxgi_mgr: Option<IMFDXGIDeviceManager>,
    coded_w: u32,
    coded_h: u32,
    vis_w: u32,
    vis_h: u32,
    default_stride: u32,
    source_fps: f32,
    has_audio: bool,
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn create_d3d11_dxgi_manager() -> Option<(ID3D11Device, IMFDXGIDeviceManager)> {
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
        .ok()?;
        let device = device?;
        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            let _ = mt.SetMultithreadProtected(true);
        }

        let mut reset_token: u32 = 0;
        let mut mgr: Option<IMFDXGIDeviceManager> = None;
        MFCreateDXGIDeviceManager(&mut reset_token, &mut mgr).ok()?;
        let mgr = mgr?;
        mgr.ResetDevice(&device, reset_token).ok()?;
        Some((device, mgr))
    }
}

fn query_stream_geometry(mt: &IMFMediaType) -> Result<(u32, u32, u32, u32, u32, f32), String> {
    unsafe {
        let packed_size = mt
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map_err(|e| format!("MF_MT_FRAME_SIZE missing: {e}"))?;
        let coded_w = ((packed_size >> 32) as u32).max(2);
        let coded_h = ((packed_size & 0xFFFF_FFFF) as u32).max(2);

        // Respect display aperture (e.g., 1080p H.264 coded as 1920x1088).
        let mut vis_w = coded_w;
        let mut vis_h = coded_h;
        let mut blob = [0u8; 16];
        let mut blob_size: u32 = 0;
        if mt
            .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut blob, Some(&mut blob_size))
            .is_ok()
            && blob_size >= 16
        {
            // MFVideoArea = { OffsetX (4), OffsetY (4), Area.cx (i32 @ 8), Area.cy (i32 @ 12) }
            let area_w = i32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]);
            let area_h = i32::from_le_bytes([blob[12], blob[13], blob[14], blob[15]]);
            if area_w >= 2 && area_h >= 2 && (area_w as u32) <= coded_w && (area_h as u32) <= coded_h
            {
                vis_w = area_w as u32;
                vis_h = area_h as u32;
            }
        }
        // Keep even dimensions for NV12 chroma subsampling
        vis_w = (vis_w & !1).max(2);
        vis_h = (vis_h & !1).max(2);

        let default_stride = mt
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .ok()
            .map(|v| (v as i32).unsigned_abs())
            .filter(|&s| s >= coded_w)
            .unwrap_or(coded_w);

        let source_fps = mt
            .GetUINT64(&MF_MT_FRAME_RATE)
            .ok()
            .and_then(|packed| {
                let num = (packed >> 32) as f32;
                let den = (packed & 0xFFFF_FFFF) as f32;
                (den > 0.0 && num > 0.0).then_some((num / den).clamp(1.0, 120.0))
            })
            .unwrap_or(30.0);

        Ok((coded_w, coded_h, vis_w, vis_h, default_stride, source_fps))
    }
}

fn open_mf_reader(path: &Path, hardware_decode: bool) -> Result<MfReaderSession, String> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 4).map_err(|e| format!("MFCreateAttributes: {e}"))?;
        let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned null".to_string())?;

        let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
        let _ = attrs.SetUINT32(
            &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
            if hardware_decode { 1 } else { 0 },
        );

        let (d3d_device, dxgi_mgr) = if hardware_decode {
            match create_d3d11_dxgi_manager() {
                Some((dev, mgr)) => {
                    let _ = attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &mgr);
                    (Some(dev), Some(mgr))
                }
                None => (None, None),
            }
        } else {
            (None, None)
        };

        let wide = to_wide_null(path.as_os_str());
        let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs)
            .map_err(|e| format!("MFCreateSourceReaderFromURL failed: {e}"))?;

        let video_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let audio_stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

        let has_audio = reader.GetNativeMediaType(audio_stream, 0).is_ok();
        let _ = reader.SetStreamSelection(audio_stream, false);
        reader
            .SetStreamSelection(video_stream, true)
            .map_err(|e| format!("SetStreamSelection(video): {e}"))?;

        // Request native NV12 output so GPU shader handles BT.709->RGB directly.
        let out_type = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
        out_type
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(|e| format!("SetGUID major: {e}"))?;
        out_type
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
            .map_err(|e| format!("SetGUID nv12: {e}"))?;
        reader
            .SetCurrentMediaType(video_stream, None, &out_type)
            .map_err(|e| format!("SetCurrentMediaType(NV12) failed: {e}"))?;

        let actual_type = reader
            .GetCurrentMediaType(video_stream)
            .map_err(|e| format!("GetCurrentMediaType: {e}"))?;
        let (coded_w, coded_h, vis_w, vis_h, default_stride, source_fps) =
            query_stream_geometry(&actual_type)?;

        Ok(MfReaderSession {
            reader,
            _d3d_device: d3d_device,
            _dxgi_mgr: dxgi_mgr,
            coded_w,
            coded_h,
            vis_w,
            vis_h,
            default_stride,
            source_fps,
            has_audio,
        })
    }
}

fn copy_nv12_from_sample(
    sample: &IMFSample,
    session: &MfReaderSession,
    dst: &mut Vec<u8>,
) -> Result<(), String> {
    let w = session.vis_w as usize;
    let h = session.vis_h as usize;
    let coded_h = session.coded_h as usize;
    let frame_bytes = w * h * 3 / 2;
    if dst.len() != frame_bytes {
        dst.resize(frame_bytes, 0);
    }

    unsafe {
        let buffer: IMFMediaBuffer = sample
            .ConvertToContiguousBuffer()
            .map_err(|e| format!("ConvertToContiguousBuffer: {e}"))?;

        // Prefer IMF2DBuffer::Lock2D for exact hardware surface row pitch.
        if let Ok(buf2d) = buffer.cast::<IMF2DBuffer>() {
            let mut scanline0: *mut u8 = std::ptr::null_mut();
            let mut pitch_i32: i32 = 0;
            if buf2d.Lock2D(&mut scanline0, &mut pitch_i32).is_ok()
                && !scanline0.is_null()
                && pitch_i32 > 0
            {
                let pitch = pitch_i32 as usize;
                let uv_h = h / 2;
                let res = if pitch >= w {
                    // Copy Y plane (vis_h rows of vis_w)
                    for row in 0..h {
                        let src_row = scanline0.add(row * pitch);
                        std::ptr::copy_nonoverlapping(src_row, dst.as_mut_ptr().add(row * w), w);
                    }
                    // Copy interleaved UV plane starting after coded_h rows
                    let uv_src_base = scanline0.add(coded_h * pitch);
                    let uv_dst_base = dst.as_mut_ptr().add(w * h);
                    for row in 0..uv_h {
                        let src_row = uv_src_base.add(row * pitch);
                        std::ptr::copy_nonoverlapping(src_row, uv_dst_base.add(row * w), w);
                    }
                    Ok(())
                } else {
                    Err("Invalid 2D NV12 pitch".to_string())
                };
                let _ = buf2d.Unlock2D();
                return res;
            }
        }

        // Fallback to linear IMFMediaBuffer::Lock
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut max_len: u32 = 0;
        let mut cur_len: u32 = 0;
        buffer
            .Lock(&mut ptr, Some(&mut max_len), Some(&mut cur_len))
            .map_err(|e| format!("IMFMediaBuffer::Lock: {e}"))?;

        let stride = (session.default_stride as usize).max(w);
        let uv_h = h / 2;
        let needed_coded = stride * coded_h + stride * uv_h;
        let needed_vis = stride * h + stride * uv_h;

        let res = if !ptr.is_null() && (cur_len as usize) >= needed_vis {
            let uv_offset_rows = if (cur_len as usize) >= needed_coded {
                coded_h
            } else {
                h
            };
            for row in 0..h {
                let src_row = ptr.add(row * stride);
                std::ptr::copy_nonoverlapping(src_row, dst.as_mut_ptr().add(row * w), w);
            }
            let uv_src_base = ptr.add(uv_offset_rows * stride);
            let uv_dst_base = dst.as_mut_ptr().add(w * h);
            for row in 0..uv_h {
                let src_row = uv_src_base.add(row * stride);
                std::ptr::copy_nonoverlapping(src_row, uv_dst_base.add(row * w), w);
            }
            Ok(())
        } else {
            Err("NV12 linear buffer shorter than expected".to_string())
        };

        let _ = buffer.Unlock();
        res
    }
}

fn read_next_nv12_sample(
    session: &mut MfReaderSession,
    dst: &mut Vec<u8>,
) -> Result<Option<i64>, String> {
    let video_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let mut eof_retried = false;

    loop {
        let mut flags: u32 = 0;
        let mut timestamp_100ns: i64 = 0;
        let mut sample: Option<IMFSample> = None;

        unsafe {
            session
                .reader
                .ReadSample(
                    video_stream,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp_100ns),
                    Some(&mut sample),
                )
                .map_err(|e| format!("ReadSample failed: {e}"))?;
        }

        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
            if let Ok(actual) = unsafe { session.reader.GetCurrentMediaType(video_stream) } {
                if let Ok((cw, ch, vw, vh, stride, fps)) = query_stream_geometry(&actual) {
                    session.coded_w = cw;
                    session.coded_h = ch;
                    session.vis_w = vw;
                    session.vis_h = vh;
                    session.default_stride = stride;
                    session.source_fps = fps;
                }
            }
        }

        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            if eof_retried {
                return Ok(None);
            }
            eof_retried = true;
            let zero_pos = PROPVARIANT::from(0i64);
            let _ = unsafe { session.reader.SetCurrentPosition(&GUID::zeroed(), &zero_pos) };
            continue;
        }

        if let Some(s) = sample {
            copy_nv12_from_sample(&s, session, dst)?;
            return Ok(Some(timestamp_100ns));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_mf_loop(
    path: &Path,
    fps_limit: u32,
    hardware_decode: bool,
    init_tx: mpsc::SyncSender<Result<InitOutcome, String>>,
    latest_frame: Arc<Mutex<Option<Nv12Frame>>>,
    recycle_buf: Arc<Mutex<Option<Vec<u8>>>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let _guard = match ComMfGuard::new() {
        Ok(g) => g,
        Err(e) => {
            let _ = init_tx.send(Err(e));
            return;
        }
    };

    // Try hardware-accelerated Media Foundation first; if it fails, try software MF before falling back to FFmpeg.
    let mut use_hw = hardware_decode;
    let mut session = match open_mf_reader(path, use_hw) {
        Ok(s) => s,
        Err(hw_err) if use_hw => {
            log::debug!("MF HW init failed ({hw_err}), retrying MF software transforms");
            use_hw = false;
            match open_mf_reader(path, false) {
                Ok(s) => s,
                Err(sw_err) => {
                    let _ = init_tx.send(Err(sw_err));
                    return;
                }
            }
        }
        Err(e) => {
            let _ = init_tx.send(Err(e));
            return;
        }
    };

    let mut first_buf = Vec::new();
    if let Err(e) = read_next_nv12_sample(&mut session, &mut first_buf) {
        let _ = init_tx.send(Err(e));
        return;
    }

    log::info!(
        "Native Windows Media Foundation decoder active for {} ({}x{} @ {:.1} fps, hw={})",
        path.display(),
        session.vis_w,
        session.vis_h,
        session.source_fps,
        use_hw
    );

    let first_frame = Nv12Frame {
        width: session.vis_w,
        height: session.vis_h,
        data: first_buf,
    };
    let has_audio = session.has_audio;
    if init_tx
        .send(Ok(InitOutcome {
            has_audio,
            first_frame,
        }))
        .is_err()
    {
        return;
    }

    let long_pause_unload = Duration::from_secs(12);
    let mut active_session = Some(session);

    while !stop.load(Ordering::Relaxed) {
        if active_session.is_none() {
            while paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(80));
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }
            match open_mf_reader(path, use_hw) {
                Ok(s) => active_session = Some(s),
                Err(e) => {
                    log::error!("Failed to reopen MF reader after pause: {e}");
                    break;
                }
            }
        }

        let Some(sess) = active_session.as_mut() else {
            break;
        };

        let eff_fps = sess.source_fps.min(fps_limit.max(1) as f32).max(1.0);
        let frame_interval = Duration::from_secs_f64(1.0 / (eff_fps as f64));
        let frame_bytes = (sess.vis_w as usize) * (sess.vis_h as usize) * 3 / 2;
        let mut buf = vec![0u8; frame_bytes];
        let mut next_frame_due = Instant::now() + frame_interval;
        let mut pause_started: Option<Instant> = None;

        while !stop.load(Ordering::Relaxed) {
            if paused.load(Ordering::Relaxed) {
                let ps = *pause_started.get_or_insert_with(Instant::now);
                if ps.elapsed() >= long_pause_unload {
                    // Long pause: drop MF reader + D3D11 device + buffer and trim working set!
                    log::debug!("Long pause reached — unloading Media Foundation reader");
                    active_session = None;
                    drop(buf);
                    if let Ok(mut g) = recycle_buf.lock() {
                        *g = None;
                    }
                    platform::trim_process_memory();
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
                next_frame_due = Instant::now();
                continue;
            }
            pause_started = None;

            // Pace presentation to target FPS before decoding next frame so we never burn extra decode work.
            let now = Instant::now();
            if next_frame_due > now {
                let mut rem = next_frame_due - now;
                while !rem.is_zero()
                    && !stop.load(Ordering::Relaxed)
                    && !paused.load(Ordering::Relaxed)
                {
                    let step = rem.min(Duration::from_millis(20));
                    std::thread::sleep(step);
                    rem = next_frame_due.saturating_duration_since(Instant::now());
                }
                if stop.load(Ordering::Relaxed) || paused.load(Ordering::Relaxed) {
                    continue;
                }
                next_frame_due += frame_interval;
            } else {
                next_frame_due = now + frame_interval;
            }

            // Skip extra source frames if source FPS exceeds fps_limit (e.g., 60fps video at 30fps cap)
            let skip_count = ((sess.source_fps / eff_fps).round() as usize).saturating_sub(1);
            let video_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            for _ in 0..skip_count {
                let mut f: u32 = 0;
                let mut s: Option<IMFSample> = None;
                let _ = unsafe {
                    sess.reader
                        .ReadSample(video_stream, 0, None, Some(&mut f), None, Some(&mut s))
                };
                if (f & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
                    let zero_pos = PROPVARIANT::from(0i64);
                    let _ = unsafe { sess.reader.SetCurrentPosition(&GUID::zeroed(), &zero_pos) };
                    break;
                }
            }

            match read_next_nv12_sample(sess, &mut buf) {
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => {
                    active_session = None;
                    break;
                }
            }

            if stop.load(Ordering::Relaxed) {
                break;
            }

            let cur_w = sess.vis_w;
            let cur_h = sess.vis_h;
            let cur_bytes = buf.len();

            if let Ok(mut slot) = latest_frame.lock() {
                if let Some(mut old) = slot.take() {
                    if old.data.len() == cur_bytes {
                        std::mem::swap(&mut old.data, &mut buf);
                        old.width = cur_w;
                        old.height = cur_h;
                        *slot = Some(old);
                    } else {
                        let next_buf = recycle_buf
                            .lock()
                            .ok()
                            .and_then(|mut g| g.take())
                            .filter(|v| v.len() == cur_bytes)
                            .unwrap_or_else(|| vec![0u8; cur_bytes]);
                        let ready = std::mem::replace(&mut buf, next_buf);
                        *slot = Some(Nv12Frame {
                            width: cur_w,
                            height: cur_h,
                            data: ready,
                        });
                    }
                } else {
                    let next_buf = recycle_buf
                        .lock()
                        .ok()
                        .and_then(|mut g| g.take())
                        .filter(|v| v.len() == cur_bytes)
                        .unwrap_or_else(|| vec![0u8; cur_bytes]);
                    let ready = std::mem::replace(&mut buf, next_buf);
                    *slot = Some(Nv12Frame {
                        width: cur_w,
                        height: cur_h,
                        data: ready,
                    });
                }
            }
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::ffmpeg;

    #[test]
    fn media_foundation_decodes_mp4_nv12_in_process() {
        let Some(paths) = ffmpeg::find_ffmpeg() else {
            return;
        };
        let tmp_mp4 = std::env::temp_dir().join("vellum_mf_smoke_test.mp4");
        let status = std::process::Command::new(&paths.ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=0.4:size=320x180:rate=30",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&tmp_mp4)
            .status();
        if !status.is_ok_and(|s| s.success()) || !tmp_mp4.exists() {
            return;
        }

        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        let res = MfVideoPlayer::start(tmp_mp4.clone(), 30, true, wake);
        let (player, first) = res.expect("Media Foundation should decode H.264 MP4 natively");
        assert_eq!(first.width, 320);
        assert_eq!(first.height, 180);
        assert_eq!(first.data.len(), 320 * 180 * 3 / 2);
        assert!(first.data.iter().any(|&b| b > 16), "first frame should be non-blank");
        player.recycle_buffer(first.data);

        // Wait briefly for at least one subsequent looped/streamed frame
        let mut got_next = false;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if let Some(f) = player.take_latest_frame() {
                assert_eq!(f.width, 320);
                assert_eq!(f.height, 180);
                assert_eq!(f.data.len(), 320 * 180 * 3 / 2);
                player.recycle_buffer(f.data);
                got_next = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(got_next, "Media Foundation should stream subsequent NV12 frames");
        drop(player);
        let _ = std::fs::remove_file(&tmp_mp4);
    }
}
